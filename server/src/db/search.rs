//! Run a parsed search query ([`super::search_query`]) against SQLite: FTS for words and
//! phrases, SQL conditions for operators, one hit per thread, ordered by the query's sort.
//!
//! Positive message conditions (`from:`, `to:`, `cc:`, `subject:`, `filename:`,
//! `has:attachment`, dates, words) must hold for one message of the thread; negated ones
//! exclude the thread when any message matches. `is:` / `label:` / `in:` are thread state.

use std::collections::HashMap;

use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, params_from_iter};

use super::DbResult;
use super::categories::{self, Category};
use super::search_query::{Clause, Cond, Query, Scope, Sort, fts_text};
use super::threads::{SearchHit, THREAD_COLS, ThreadRow};
use super::{search_compound, search_suggest, vocab_words};

/// Attachment file names of a message (replaces what was stored).
pub fn set_attachment_names(conn: &Connection, gm_msgid: i64, names: &[String]) -> DbResult<()> {
    conn.execute(
        "DELETE FROM message_attachments WHERE gm_msgid = ?1",
        [gm_msgid],
    )?;
    let mut stmt = conn.prepare_cached(
        "INSERT OR IGNORE INTO message_attachments (gm_msgid, filename) VALUES (?1, ?2)",
    )?;
    for n in names.iter().filter(|n| !n.trim().is_empty()) {
        stmt.execute(rusqlite::params![gm_msgid, n])?;
    }
    Ok(())
}

/// SQL builder with positional `?N` parameters.
struct Sql {
    vals: Vec<Value>,
    /// `category:` value -> sender addresses (resolved before the SQL is built).
    cats: HashMap<String, Vec<String>>,
}

impl Sql {
    fn p(&mut self, v: impl Into<Value>) -> String {
        self.vals.push(v.into());
        format!("?{}", self.vals.len())
    }

    /// `%value%` for LIKE with `\` escapes.
    fn like(&mut self, v: &str) -> String {
        let e = v
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        self.p(format!("%{e}%"))
    }

    fn me_list(&mut self, me: &[String]) -> String {
        if me.is_empty() {
            return "(NULL)".into();
        }
        let ps: Vec<String> = me.iter().map(|a| self.p(a.to_lowercase())).collect();
        format!("({})", ps.join(","))
    }

    /// Condition on message alias `m` (only for [`Cond::per_message`]).
    fn msg_cond(&mut self, c: &Cond, m: &str, me: &[String], now: i64) -> String {
        let addr_field = |s: &mut Sql, field: &str, v: &str| -> String {
            if v == "me" {
                let ors: Vec<String> = me
                    .iter()
                    .map(|a| format!("lower({m}.{field}) LIKE {} ESCAPE '\\'", s.like(a)))
                    .collect();
                if ors.is_empty() {
                    "0".into()
                } else {
                    format!("({})", ors.join(" OR "))
                }
            } else {
                format!("{m}.{field} LIKE {} ESCAPE '\\'", s.like(v))
            }
        };
        match c {
            Cond::From(v) if v == "me" => {
                format!("lower({m}.from_addr) IN {}", self.me_list(me))
            }
            Cond::From(v) => {
                let a = self.like(v);
                format!(
                    "({m}.from_addr LIKE {a} ESCAPE '\\' OR {m}.from_name LIKE {a} ESCAPE '\\')"
                )
            }
            Cond::To(v) => addr_field(self, "to_addrs", v),
            Cond::Cc(v) => addr_field(self, "cc_addrs", v),
            Cond::Subject(v) => format!("{m}.subject LIKE {} ESCAPE '\\'", self.like(v)),
            Cond::Filename(v) => format!(
                "EXISTS (SELECT 1 FROM message_attachments a WHERE a.gm_msgid = {m}.gm_msgid \
                 AND a.filename LIKE {} ESCAPE '\\')",
                self.like(v)
            ),
            Cond::Category(v) => {
                let addrs = self.cats.get(v).cloned().unwrap_or_default();
                if addrs.is_empty() {
                    "0".into()
                } else {
                    let ps: Vec<String> = addrs.into_iter().map(|a| self.p(a)).collect();
                    format!("lower({m}.from_addr) IN ({})", ps.join(","))
                }
            }
            Cond::HasAttachment => format!("{m}.has_attachments = 1"),
            Cond::OlderThan(s) => format!("{m}.received_at < {}", self.p(now - s)),
            Cond::NewerThan(s) => format!("{m}.received_at >= {}", self.p(now - s)),
            Cond::Before(t) => format!("{m}.received_at < {}", self.p(*t)),
            Cond::After(t) => format!("{m}.received_at >= {}", self.p(*t)),
            Cond::Larger(n) => format!("{m}.size > {}", self.p(*n)),
            Cond::Smaller(n) => format!("{m}.size < {}", self.p(*n)),
            Cond::Text { .. } => {
                let q = self.p(fts_term(c));
                format!("{m}.id IN (SELECT rowid FROM messages_fts WHERE messages_fts MATCH {q})")
            }
            Cond::Any(alts) => {
                let parts: Vec<String> = alts
                    .iter()
                    .map(|a| {
                        let c = self.msg_cond(&a.cond, m, me, now);
                        if a.neg { format!("NOT ({c})") } else { c }
                    })
                    .collect();
                format!("({})", parts.join(" OR "))
            }
            _ => "1".into(),
        }
    }

    /// Thread-state condition on alias `t`.
    fn thread_cond(&mut self, c: &Cond) -> String {
        match c {
            Cond::Label(v) => {
                let a = self.p(v.clone());
                format!(
                    "EXISTS (SELECT 1 FROM thread_labels l WHERE l.gm_thrid = t.gm_thrid \
                     AND (l.label = {a} COLLATE NOCASE OR replace(replace(l.label, ' ', '-'), '/', '-') = {a} COLLATE NOCASE))"
                )
            }
            Cond::Project(v) => {
                let a = self.p(v.clone());
                // `Projects/<name>`: the name part, lower case, spaces as `-` (`projects::slug`).
                format!(
                    "EXISTS (SELECT 1 FROM thread_labels l WHERE l.gm_thrid = t.gm_thrid \
                     AND l.label LIKE 'Projects/_%' \
                     AND lower(replace(substr(l.label, 10), ' ', '-')) = {a})"
                )
            }
            Cond::Unread => "t.unread_count > 0".into(),
            Cond::Read => "t.unread_count = 0".into(),
            Cond::Starred => "t.pinned = 1".into(),
            Cond::Snoozed => "t.snoozed_until IS NOT NULL".into(),
            Cond::Muted => "t.muted = 1".into(),
            Cond::Needs => "t.needs_action = 1".into(),
            _ => "1".into(),
        }
    }

    fn scope(&mut self, s: Scope, me: &[String]) -> String {
        const LIVE: &str = "t.trashed_at IS NULL";
        match s {
            Scope::Inbox => format!("(t.container != 'done' AND {LIVE})"),
            Scope::Container(c) => format!(
                "(t.container = {} AND {LIVE})",
                self.p(c.as_str().to_string())
            ),
            Scope::Trash => {
                "(t.trashed_at IS NOT NULL AND coalesce(t.trash_dest, '') != 'junk')".into()
            }
            Scope::Spam => "(t.trashed_at IS NOT NULL AND t.trash_dest = 'junk')".into(),
            Scope::Sent => format!(
                "(EXISTS (SELECT 1 FROM messages ms WHERE ms.gm_thrid = t.gm_thrid \
                 AND lower(ms.from_addr) IN {}) AND {LIVE})",
                self.me_list(me)
            ),
            Scope::Anywhere => "1".into(),
        }
    }
}

/// One FTS5 term: quoted (safe), `*` when prefix-matched, spelling variants ORed.
fn fts_term(c: &Cond) -> String {
    match c {
        Cond::Text { text, prefix } => fts_text(text, *prefix),
        _ => String::new(),
    }
}

/// `MATCH` expression of a word, phrase or `OR` group of those.
fn word_expr(c: &Cond) -> Option<String> {
    match c {
        Cond::Text { .. } => Some(fts_term(c)),
        Cond::Any(alts) if c.is_fts() => {
            let parts: Vec<String> = alts.iter().map(|a| fts_term(&a.cond)).collect();
            Some(format!("({})", parts.join(" OR ")))
        }
        _ => None,
    }
}

/// Positive FTS words of the query: (`MATCH` expression, lowercase plain word when it may be
/// split or joined).
fn fts_items(q: &Query) -> Vec<(String, Option<String>)> {
    q.clauses
        .iter()
        .filter(|c| !c.neg)
        .filter_map(|c| {
            let e = word_expr(&c.cond)?;
            let plain = match &c.cond {
                Cond::Text { text, .. } if search_compound::joinable(text) => {
                    Some(text.to_lowercase())
                }
                _ => None,
            };
            Some((e, plain))
        })
        .collect()
}

/// Positive FTS words of the query joined into one `MATCH` expression (empty: no text), without
/// compound joins (tests compare it with the pre-v20 search).
#[cfg(test)]
fn match_expr(q: &Query) -> String {
    match_expr_with(q, &Loose::default())
}

/// Longest query (in words) whose adjacent words are tried as one compound.
const MAX_JOIN_WORDS: usize = 12;
/// Words ending in a query word that step 3 also tries (most frequent first).
const MAX_TAILS: usize = 20;

/// Wider matches of the query's words, found by lookups (`conn`).
#[derive(Default)]
struct Loose {
    /// Plain word -> its parts (2 or 3), ladder step 3.
    splits: HashMap<String, Vec<String>>,
    /// Plain word -> indexed words ending in it (`nummer` -> `kundennummer`), ladder step 3.
    tails: HashMap<String, Vec<String>>,
    /// (first item, item count, joined spellings that some indexed word starts with).
    joins: Vec<(usize, usize, Vec<String>)>,
}

/// Joins of 2 or 3 adjacent plain words that some indexed word starts with.
fn find_joins(
    conn: &Connection,
    items: &[(String, Option<String>)],
) -> DbResult<Vec<(usize, usize, Vec<String>)>> {
    let mut out = Vec::new();
    if items.len() > MAX_JOIN_WORDS {
        return Ok(out);
    }
    for k in [2usize, 3] {
        for j in 0..items.len().saturating_sub(k - 1) {
            let words: Option<Vec<&str>> =
                items[j..j + k].iter().map(|(_, w)| w.as_deref()).collect();
            let Some(words) = words else { continue };
            let mut live = Vec::new();
            for v in search_compound::join_variants(&words) {
                if search_compound::prefix_indexed(conn, &v)? {
                    live.push(v);
                }
            }
            if !live.is_empty() {
                out.push((j, k, live));
            }
        }
    }
    Ok(out)
}

/// The step 1 expression: the query's words, plus adjacent words joined into a compound
/// (`kunden nummer` -> `"kundennummer"*`) when the index has such a word.
fn query_expr(conn: &Connection, q: &Query) -> DbResult<String> {
    let joins = find_joins(conn, &fts_items(q))?;
    Ok(match_expr_with(
        q,
        &Loose {
            joins,
            ..Loose::default()
        },
    ))
}

/// `MATCH` expression of the query with the wider matches of `loose`: a word also matches as
/// its parts or as a word ending in it; each join is one more alternative of the whole query.
fn match_expr_with(q: &Query, loose: &Loose) -> String {
    let items = fts_items(q);
    let base: Vec<String> = items
        .iter()
        .map(|(e, w)| {
            let mut alts = vec![e.clone()];
            if let Some(w) = w {
                if let Some(parts) = loose.splits.get(w) {
                    let p: Vec<String> = parts.iter().map(|p| format!("\"{p}\"*")).collect();
                    alts.push(format!("({})", p.join(" AND ")));
                }
                if let Some(t) = loose.tails.get(w) {
                    alts.extend(t.iter().map(|t| format!("\"{t}\"")));
                }
            }
            if alts.len() == 1 {
                alts.remove(0)
            } else {
                format!("({})", alts.join(" OR "))
            }
        })
        .collect();
    let mut out = vec![base.join(" AND ")];
    // Join alternatives use the plain words (no tails / splits): a long query would otherwise
    // repeat every word's alternatives once per join.
    let plain: Vec<String> = items.iter().map(|(e, _)| e.clone()).collect();
    for (j, k, spellings) in &loose.joins {
        let mut v = plain.clone();
        let terms: Vec<String> = spellings.iter().map(|s| format!("\"{s}\"*")).collect();
        v[*j] = format!("({})", terms.join(" OR "));
        v.drain(j + 1..j + k);
        out.push(v.join(" AND "));
    }
    if out.len() == 1 {
        out.remove(0)
    } else {
        let parts: Vec<String> = out.iter().map(|a| format!("({a})")).collect();
        parts.join(" OR ")
    }
}

/// The query's conditions split by where they apply.
struct Parts {
    /// On thread alias `t`: thread state, negated message conditions (`NOT EXISTS`), scope.
    thread: Vec<String>,
    /// Positive message conditions on alias `m` (one message must meet all of them and the
    /// words), without the words themselves.
    msg: Vec<String>,
}

impl Sql {
    /// Builder with the query's `category:` values resolved to sender addresses.
    fn new(conn: &Connection, q: &Query, me: &[String]) -> DbResult<Self> {
        let mut cats = HashMap::new();
        let mut vals = Vec::new();
        fn category_values<'a>(cs: &'a [Clause], out: &mut Vec<&'a String>) {
            for c in cs {
                match &c.cond {
                    Cond::Category(v) => out.push(v),
                    Cond::Any(alts) => category_values(alts, out),
                    _ => {}
                }
            }
        }
        category_values(&q.clauses, &mut vals);
        for v in vals {
            if !cats.contains_key(v) {
                let addrs = categories::addrs_in_category(conn, me, v.parse::<Category>().ok())?;
                cats.insert(v.clone(), addrs);
            }
        }
        Ok(Sql {
            vals: Vec::new(),
            cats,
        })
    }

    /// A fresh builder (no parameters) sharing the resolved categories.
    fn fresh(&self) -> Self {
        Sql {
            vals: Vec::new(),
            cats: self.cats.clone(),
        }
    }

    fn parts(&mut self, q: &Query, me: &[String], now: i64) -> Parts {
        let mut p = Parts {
            thread: Vec::new(),
            msg: Vec::new(),
        };
        for c in &q.clauses {
            if !c.neg && c.cond.is_fts() {
                continue;
            }
            if let Cond::Any(alts) = &c.cond {
                if c.cond.per_message() {
                    p.msg.push(self.msg_cond(&c.cond, "m", me, now));
                } else {
                    // A thread-level alternative: message-level ones hold on any message.
                    let parts: Vec<String> = alts
                        .iter()
                        .map(|a| {
                            let one = if a.cond.per_message() {
                                let m3 = self.msg_cond(&a.cond, "m3", me, now);
                                format!(
                                    "EXISTS (SELECT 1 FROM messages m3 WHERE m3.gm_thrid = t.gm_thrid AND {m3})"
                                )
                            } else {
                                self.thread_cond(&a.cond)
                            };
                            if a.neg { format!("NOT ({one})") } else { one }
                        })
                        .collect();
                    p.thread.push(format!("({})", parts.join(" OR ")));
                }
                continue;
            }
            if !c.cond.per_message() {
                let t = self.thread_cond(&c.cond);
                p.thread.push(if c.neg { format!("NOT ({t})") } else { t });
            } else if c.neg {
                let m2 = self.msg_cond(&c.cond, "m2", me, now);
                p.thread.push(format!(
                    "NOT EXISTS (SELECT 1 FROM messages m2 WHERE m2.gm_thrid = t.gm_thrid AND {m2})"
                ));
            } else {
                p.msg.push(self.msg_cond(&c.cond, "m", me, now));
            }
        }
        if q.scopes.is_empty() {
            // Literal form of the partial index `idx_threads_date_live`.
            p.thread.push("t.trashed_at IS NULL".into());
        } else {
            let ors: Vec<String> = q.scopes.iter().map(|sc| self.scope(*sc, me)).collect();
            p.thread.push(format!("({})", ors.join(" OR ")));
        }
        p
    }
}

/// `AND`-joined conditions, `1` when there are none.
fn all(conds: &[String]) -> String {
    if conds.is_empty() {
        "1".into()
    } else {
        conds.join(" AND ")
    }
}

/// Date order of the results (`best` without words is newest first).
fn date_order(sort: Sort) -> &'static str {
    match sort {
        Sort::Oldest => "t.last_message_at ASC, t.gm_thrid ASC",
        _ => "t.last_message_at DESC, t.gm_thrid DESC",
    }
}

/// `bm25` over (from_name, from_addr, subject, body_text): subject counts most.
const BM25: &str = "bm25(messages_fts, 4, 4, 6, 1)";

/// Phase 1: the ids of up to `limit` matching threads in result order. Words: FTS hits
/// (`best`: bm25 times a recency factor, thread score = its best message); no words: threads
/// in date order with `EXISTS` on their messages. No snippets here.
fn phase1(
    mut s: Sql,
    q: &Query,
    me: &[String],
    now: i64,
    limit: i64,
    words: &str,
    since: Option<&Cutoff>,
) -> (String, Vec<Value>) {
    let words = words.to_string();
    let p = s.parts(q, me, now);
    let tw = all(&p.thread);
    let mw = all(&p.msg);
    let sql = if words.is_empty() {
        format!(
            "SELECT t.gm_thrid FROM threads t
             WHERE {tw} AND EXISTS (SELECT 1 FROM messages m WHERE m.gm_thrid = t.gm_thrid AND {mw})
             ORDER BY {order} LIMIT {lim}",
            order = date_order(if q.sort == Sort::Oldest {
                Sort::Oldest
            } else {
                Sort::Newest
            }),
            lim = s.p(limit)
        )
    } else if q.sort == Sort::Best {
        let w = s.p(words);
        let n = s.p(now);
        // Very common words: `bm25` only for messages of threads active since the cutoff of
        // [`since_bound`] (the others cannot reach the page).
        let capped = match since {
            Some(cut) => {
                let recent = format!(
                    "+rowid IN (SELECT m0.id FROM threads t0 CROSS JOIN messages m0 ON m0.gm_thrid = t0.gm_thrid WHERE t0.last_message_at >= {})",
                    s.p(cut.since)
                );
                if cut.rare.is_empty() {
                    format!(" AND {recent}")
                } else {
                    format!(
                        " AND ({recent} OR +rowid IN (SELECT rowid FROM messages_fts WHERE messages_fts MATCH {}))",
                        s.p(cut.rare.clone())
                    )
                }
            }
            None => String::new(),
        };
        format!(
            "WITH f AS MATERIALIZED (
                SELECT rowid AS id, {BM25} AS r FROM messages_fts
                WHERE messages_fts MATCH {w}{capped}
            ), h AS (
                SELECT m.gm_thrid AS thr, MIN(f.r) AS r FROM f CROSS JOIN messages m INDEXED BY idx_messages_fts_cover ON m.id = f.id
                WHERE {mw} GROUP BY m.gm_thrid
            )
            SELECT t.gm_thrid FROM h JOIN threads t ON t.gm_thrid = h.thr
            WHERE {tw}
            ORDER BY {rank}, t.last_message_at DESC, t.gm_thrid DESC LIMIT {lim}",
            rank = relevance("h.r", &n),
            lim = s.p(limit)
        )
    } else {
        let w = s.p(words);
        format!(
            "SELECT t.gm_thrid FROM threads t
             WHERE {tw} AND t.gm_thrid IN (
                SELECT m.gm_thrid FROM messages_fts CROSS JOIN messages m INDEXED BY idx_messages_fts_cover ON m.id = messages_fts.rowid
                WHERE messages_fts MATCH {w} AND {mw}
             )
             ORDER BY {order} LIMIT {lim}",
            order = date_order(q.sort),
            lim = s.p(limit)
        )
    };
    (sql, s.vals)
}

/// `best` order of a thread: weighted `bm25` (negative, lower is better) times a recency factor
/// between 1 (old) and 2 (new; half after 30 days).
fn relevance(r: &str, now: &str) -> String {
    format!("{r} * (1.0 + 1.0 / (1.0 + max({now} - t.last_message_at, 0) / 2592000.0))")
}

/// fix3: messages [`top_bound`] reads (best `bm25`), at least; grown 4x per round.
const TOP_L: i64 = if cfg!(test) { 4 } else { 2000 };
/// Largest [`top_bound`] read before ranking everything. One round in production: every round
/// computes `bm25` for every match again, and when scores are flat (the `l`-th as good as the
/// page) a larger read rarely decides.
const TOP_MAX: i64 = if cfg!(test) { 256 } else { 2000 };

/// Matches above which `best` looks for a cutoff ([`since_bound`]); below, all are ranked.
/// (Unit tests prune from 3 matches, so every `best` query there takes the pruned path.)
const PRUNE_FROM: i64 = if cfg!(test) { 3 } else { 10_000 };

/// Newest matches whose ranking bounds the `limit`-th score in [`since_bound`] (at least).
const PROBE: i64 = if cfg!(test) { 20 } else { 2000 };

/// The phrases (`"..."` or `"..."*`) of a `MATCH` expression we built (quotes never nest).
fn phrases(expr: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = expr;
    while let Some(i) = rest.find('"') {
        let Some(j) = rest[i + 1..].find('"') else {
            break;
        };
        let mut end = i + 1 + j + 1;
        if rest[end..].starts_with('*') {
            end += 1;
        }
        out.push(&rest[i..end]);
        rest = &rest[end..];
    }
    out
}

/// fix2: `best` ranks every match, but for very common words only threads that can still reach
/// the first `limit` need `bm25`. A thread scores `r * f`: `r` = `bm25` of its best message
/// (negative, `|r| <= (k1 + 1) * sum of the phrases' IDF`, FTS5 defaults k1 = 1.2), `f` = the
/// recency factor of [`relevance`] in (1, 2], falling with the thread's age. Ranking the newest
/// [`PROBE`] matches gives `limit` threads whose true scores are at most `u` (their best message
/// can only be better), so the `limit`-th best score is `<= u`; a thread with
/// `r_min * f > u` (`r_min` = the bound) cannot get there. That is a minimum `f`, i.e. a
/// `last_message_at` cutoff. `None`: no useful cutoff (rank everything).
#[allow(clippy::too_many_arguments)]
fn since_bound(
    conn: &Connection,
    base: &Sql,
    q: &Query,
    me: &[String],
    now: i64,
    limit: i64,
    words: &str,
) -> DbResult<Option<Cutoff>> {
    // `limit`-th score among the newest matches.
    let mut s = base.fresh();
    let p = s.parts(q, me, now);
    let (tw, mw) = (all(&p.thread), all(&p.msg));
    let w = s.p(words.to_string());
    let n = s.p(now);
    let rank = relevance("h.r", &n);
    let sql = format!(
        "WITH f AS MATERIALIZED (
            SELECT rowid AS id, {BM25} AS r FROM messages_fts
            WHERE messages_fts MATCH {w} ORDER BY rowid DESC LIMIT {probe}
        ), h AS (
            SELECT m.gm_thrid AS thr, MIN(f.r) AS r FROM f CROSS JOIN messages m INDEXED BY idx_messages_fts_cover ON m.id = f.id
            WHERE {mw} GROUP BY m.gm_thrid
        )
        SELECT {rank} FROM h JOIN threads t ON t.gm_thrid = h.thr WHERE {tw}
        ORDER BY 1 LIMIT 1 OFFSET {off}",
        probe = PROBE.max(limit * if cfg!(test) { 2 } else { 10 }),
        off = limit - 1
    );
    let u: Option<f64> = conn
        .prepare(&sql)?
        .query_row(params_from_iter(s.vals), |r| r.get(0))
        .optional()?;
    let Some(u) = u else { return Ok(None) };
    // Lower bound of any `bm25` of this expression (IDF as FTS5 computes it, a little slack).
    let rows: f64 = conn.query_row("SELECT count(*) FROM messages", [], |r| r.get(0))?;
    // Rare phrases (a joined compound, a rare variant) would loosen the bound a lot: their
    // messages are always ranked instead, and the bound holds for all other messages.
    let mut idf_sum = 0.0;
    let mut rare = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for ph in phrases(words) {
        if !seen.insert(ph) {
            continue;
        }
        let hits: i64 = conn
            .prepare_cached(
                "SELECT count(*) FROM (SELECT 1 FROM messages_fts WHERE messages_fts MATCH ?1 LIMIT ?2)",
            )?
            .query_row(rusqlite::params![ph, RARE + 1], |r| r.get(0))?;
        if hits <= RARE {
            if hits > 0 {
                rare.push(ph.to_string());
            }
            continue;
        }
        let hits: f64 = conn
            .prepare_cached("SELECT count(*) FROM messages_fts WHERE messages_fts MATCH ?1")?
            .query_row([ph], |r| r.get(0))?;
        let idf = ((rows - hits + 0.5) / (hits + 0.5)).ln();
        idf_sum += if idf <= 0.0 { 1e-6 } else { idf };
    }
    let r_min = -2.2 * idf_sum * 1.01;
    if !(u < 0.0 && r_min < 0.0) {
        return Ok(None);
    }
    // f >= k  <=>  age <= 30 d * (1 / (k - 1) - 1).
    let k = u / r_min;
    if !(k > 1.0 && k <= 2.0) {
        return Ok(None);
    }
    let age = 2_592_000.0 * (1.0 / (k - 1.0) - 1.0);
    Ok(Some(Cutoff {
        since: now - age.ceil() as i64 - 1,
        rare: rare.join(" OR "),
    }))
}

/// Phase-1 thread ids and, when known, each thread's best message rowid.
type Found = (Vec<i64>, HashMap<i64, i64>);

/// fix3: exact `best` when [`since_bound`] finds no date cutoff (all matching mail is old, so
/// recency barely separates threads). The `L` best messages by `bm25` come straight from the
/// index (no join for the rest); `r_L` = the worst of them. A thread with no message among
/// them has every matching message at `r >= r_L`, so its score is at least `r_L * f_max`
/// (`f_max` = recency factor of the newest thread). When the `limit`-th thread found scores
/// strictly better, no unseen thread can reach the page: the result is exact. A thread that is
/// seen has its best (qualifying) message among the `L`, so its score is exact too. `None`:
/// not decided up to [`TOP_MAX`] (rank everything).
#[allow(clippy::too_many_arguments)]
fn top_bound(
    conn: &Connection,
    base: &Sql,
    q: &Query,
    me: &[String],
    now: i64,
    limit: i64,
    words: &str,
) -> DbResult<Option<Found>> {
    let f_max = newest_factor(conn, now)?;
    let mut l = TOP_L.max(limit * if cfg!(test) { 2 } else { 20 });
    let max = TOP_MAX.max(l);
    while l <= max {
        // The `l` best messages straight from the index (own statement: as a CTE of the query
        // below, SQLite spent ~45 ms more on the same rows).
        let top: Vec<(i64, f64)> = conn
            .prepare_cached(&format!(
                "SELECT rowid, {BM25} FROM messages_fts WHERE messages_fts MATCH ?1 ORDER BY 2 LIMIT ?2"
            ))?
            .query_map(rusqlite::params![words, l], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        let exhausted = (top.len() as i64) < l;
        let r_l = top.last().map_or(0.0, |t| t.1);
        let top_ids: Vec<i64> = top.iter().map(|t| t.0).collect();
        let mut s = base.fresh();
        let p = s.parts(q, me, now);
        let (tw, mw) = (all(&p.thread), all(&p.msg));
        let w = s.p(words.to_string());
        let fj = s.p(json_ids(&top_ids));
        let n = s.p(now);
        let rank = relevance("h.r", &n);
        let sql = format!(
            // `bm25` again for these rows only (exactly the values `phase1` orders by; no float
            // round trip through text).
            "WITH f AS MATERIALIZED (
                SELECT rowid AS id, {BM25} AS r FROM messages_fts
                WHERE messages_fts MATCH {w} AND +rowid IN (SELECT value FROM json_each({fj}))
            ), h AS (
                SELECT thr, r, id FROM (
                    SELECT m.gm_thrid AS thr, f.r AS r, f.id AS id, row_number() OVER (
                        PARTITION BY m.gm_thrid ORDER BY f.r, m.received_at DESC, m.gm_msgid DESC) AS k
                    FROM f CROSS JOIN messages m ON m.id = f.id WHERE {mw}
                ) WHERE k = 1
            )
            SELECT t.gm_thrid, {rank}, h.id FROM h JOIN threads t ON t.gm_thrid = h.thr
            WHERE {tw}
            ORDER BY {rank}, t.last_message_at DESC, t.gm_thrid DESC LIMIT {lim}",
            lim = s.p(limit)
        );
        let rows: Vec<(i64, f64, i64)> = conn
            .prepare(&sql)?
            .query_map(params_from_iter(s.vals), |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?
            .collect::<Result<_, _>>()?;
        // Every match was read (nothing is unseen), or the `limit`-th thread beats any unseen one.
        let decided = exhausted
            || (rows.len() as i64 == limit && rows.last().is_some_and(|r| r.1 < r_l * f_max));
        if decided {
            return Ok(Some((
                rows.iter().map(|r| r.0).collect(),
                rows.iter().map(|r| (r.0, r.2)).collect(),
            )));
        }
        l *= 4;
    }
    Ok(None)
}

/// Recency factor ([`relevance`]) of the newest thread: no thread scores above it (1 when empty).
fn newest_factor(conn: &Connection, now: i64) -> DbResult<f64> {
    let newest: Option<i64> =
        conn.query_row("SELECT max(last_message_at) FROM threads", [], |r| r.get(0))?;
    Ok(newest.map_or(1.0, |t| {
        1.0 + 1.0 / (1.0 + (now - t).max(0) as f64 / 2_592_000.0)
    }))
}

/// [`since_bound`] is tried only when the newest thread's recency factor reaches this (newest
/// mail younger than about 4 months); below, [`top_bound`] alone decides.
const SINCE_FROM: f64 = if cfg!(test) { 1.0 } else { 1.2 };

/// Whether `words` match more than `n` messages.
fn over(conn: &Connection, words: &str, n: i64) -> DbResult<bool> {
    Ok(conn
        .prepare_cached("SELECT 1 FROM messages_fts WHERE messages_fts MATCH ?1 LIMIT 1 OFFSET ?2")?
        .exists(rusqlite::params![words, n])?)
}

/// Phrases with at most this many matches are ranked in full by [`since_bound`].
const RARE: i64 = if cfg!(test) { 2 } else { 1000 };

/// Which messages `best` ranks for very common words ([`since_bound`]): those of threads active
/// since `since`, and those matching `rare` (an `OR` of phrases; empty: none).
#[derive(Debug, Clone)]
struct Cutoff {
    since: i64,
    rare: String,
}

/// Thread ids (ladder steps 2 and 4): `terms` are `MATCH` expressions, one per word.
/// `all_terms`: every term somewhere in the thread; else any term, ranked by how many
/// matched, then newest. Positive message conditions must hold on some message.
fn phase1_terms(
    mut s: Sql,
    q: &Query,
    me: &[String],
    now: i64,
    limit: i64,
    terms: &[String],
    all_terms: bool,
) -> (String, Vec<Value>) {
    let p = s.parts(q, me, now);
    let tw = all(&p.thread);
    let msg = if p.msg.is_empty() {
        String::new()
    } else {
        format!(
            " AND EXISTS (SELECT 1 FROM messages m WHERE m.gm_thrid = t.gm_thrid AND {})",
            all(&p.msg)
        )
    };
    let n = s.p(now);
    let rank = relevance("coalesce(sc.r, 0.0)", &n);
    let set = |w: &str| {
        format!(
            "SELECT DISTINCT m.gm_thrid AS thr FROM messages_fts CROSS JOIN messages m INDEXED BY idx_messages_fts_cover ON m.id = messages_fts.rowid WHERE messages_fts MATCH {w}"
        )
    };
    let sql = if all_terms {
        // fix3, exact: the threads that hold every word (few: step 1 found no message with all
        // of them), then `bm25` for those threads' messages only, every match ranked.
        let ins: Vec<String> = terms
            .iter()
            .map(|t| {
                let w = s.p(t.clone());
                format!(" AND t.gm_thrid IN ({})", set(&w))
            })
            .collect();
        let arms: Vec<String> = terms
            .iter()
            .enumerate()
            .map(|(k, t)| {
                let w = s.p(t.clone());
                format!(
                    // A materialized CTE per word: `bm25` may not sit under the aggregate.
                    "f{k} AS MATERIALIZED (SELECT rowid AS id, {BM25} AS r FROM messages_fts WHERE messages_fts MATCH {w} AND +rowid IN (SELECT m2.id FROM cand CROSS JOIN messages m2 ON m2.gm_thrid = cand.thr))"
                )
            })
            .collect();
        let order = match q.sort {
            Sort::Best => format!("{rank}, t.last_message_at DESC, t.gm_thrid DESC"),
            other => date_order(other).to_string(),
        };
        format!(
            "WITH cand AS MATERIALIZED (SELECT t.gm_thrid AS thr FROM threads t WHERE {tw}{ins}{msg}),
             {ctes},
             u AS MATERIALIZED (SELECT k, thr, MIN(r) AS r FROM ({arms}) GROUP BY k, thr),
             sc AS (SELECT thr, COUNT(*) AS n, SUM(r) AS r FROM u GROUP BY thr)
             SELECT t.gm_thrid FROM cand JOIN threads t ON t.gm_thrid = cand.thr LEFT JOIN sc ON sc.thr = t.gm_thrid
             ORDER BY {order} LIMIT {lim}",
            ins = ins.concat(),
            ctes = arms.join(",\n"),
            arms = arm_sel(terms.len()),
            lim = s.p(limit)
        )
    } else {
        // Relevance per thread: per word the best `bm25` in the thread, summed over the words.
        // fix3: every match is ranked (no newest-n cap). One word without message conditions
        // goes through `phase1` instead (`rank_step`), where cutoffs keep it fast.
        let arms: Vec<String> = terms
            .iter()
            .enumerate()
            .map(|(k, t)| {
                let w = s.p(t.clone());
                format!(
                    // A materialized CTE per word: `bm25` may not sit under the aggregate.
                    "f{k} AS MATERIALIZED (SELECT rowid AS id, {BM25} AS r FROM messages_fts WHERE messages_fts MATCH {w})"
                )
            })
            .collect();
        let scored = format!(
            "WITH {ctes}, u AS MATERIALIZED (SELECT k, thr, MIN(r) AS r FROM ({arms}) GROUP BY k, thr),
             sc AS (SELECT thr, COUNT(*) AS n, SUM(r) AS r FROM u GROUP BY thr)",
            ctes = arms.join(",\n"),
            arms = arm_sel(terms.len())
        );
        // Any-word: more words first.
        let order = match q.sort {
            Sort::Best => format!("sc.n DESC, {rank}, t.last_message_at DESC, t.gm_thrid DESC"),
            other => format!("sc.n DESC, {}", date_order(other)),
        };
        format!(
            "{scored} SELECT t.gm_thrid FROM sc JOIN threads t ON t.gm_thrid = sc.thr
             WHERE {tw}{msg} ORDER BY {order} LIMIT {lim}",
            lim = s.p(limit)
        )
    };
    (sql, s.vals)
}

/// `UNION ALL` of the per-word CTEs `f0 .. f{n-1}` of [`phase1_terms`]: (word, thread, `bm25`).
fn arm_sel(n: usize) -> String {
    (0..n)
        .map(|k| {
            format!(
                "SELECT {k} AS k, f{k}.r AS r, m.gm_thrid AS thr FROM f{k} CROSS JOIN messages m INDEXED BY idx_messages_fts_cover ON m.id = f{k}.id"
            )
        })
        .collect::<Vec<_>>()
        .join(" UNION ALL ")
}

/// Best matching message of a thread: (rank, received_at, gm_msgid, message rowid).
type Best = (f64, i64, i64, i64);

/// Phase 2a: the best message of each thread in `ids_json` (lowest weighted `bm25`, then
/// newest; newest without words) among the messages that match `words` and, with `use_msg`,
/// meet the positive message conditions.
#[allow(clippy::too_many_arguments)]
fn best_messages(
    conn: &Connection,
    mut s: Sql,
    q: &Query,
    me: &[String],
    now: i64,
    ids_json: &str,
    words: &str,
    use_msg: bool,
) -> DbResult<HashMap<i64, Best>> {
    let p = s.parts(q, me, now);
    let mw = if use_msg { all(&p.msg) } else { "1".into() };
    let idl = s.p(ids_json.to_string());
    let sql = if words.is_empty() {
        format!(
            "SELECT m.gm_thrid, m.gm_msgid, m.id, 0.0, m.received_at FROM messages m
             WHERE m.gm_thrid IN (SELECT value FROM json_each({idl})) AND {mw}"
        )
    } else {
        let w = s.p(words.to_string());
        // `+rowid`: one pass over the hit list, `bm25` only for the threads' messages.
        format!(
            "WITH x AS MATERIALIZED (
                SELECT rowid AS id, {BM25} AS r FROM messages_fts
                WHERE messages_fts MATCH {w} AND +rowid IN (SELECT m2.id FROM messages m2
                  WHERE m2.gm_thrid IN (SELECT value FROM json_each({idl}))))
             SELECT m.gm_thrid, m.gm_msgid, m.id, x.r, m.received_at
             FROM x CROSS JOIN messages m ON m.id = x.id WHERE {mw}"
        )
    };
    let mut best: HashMap<i64, Best> = HashMap::new();
    let mut stmt = conn.prepare(&sql)?;
    let mut rows = stmt.query(params_from_iter(s.vals))?;
    while let Some(r) = rows.next()? {
        let thr: i64 = r.get(0)?;
        let cand: Best = (r.get(3)?, r.get(4)?, r.get(1)?, r.get(2)?);
        let better = best
            .get(&thr)
            .is_none_or(|b| cand.0 < b.0 || (cand.0 == b.0 && (cand.1, cand.2) > (b.1, b.2)));
        if better {
            best.insert(thr, cand);
        }
    }
    Ok(best)
}

/// [`Best`] rows for messages phase 1 already picked ([`Ranked::best`]).
fn known_best(
    conn: &Connection,
    ids: &[i64],
    known: &HashMap<i64, i64>,
) -> DbResult<HashMap<i64, Best>> {
    let rowids: Vec<i64> = ids.iter().filter_map(|id| known.get(id).copied()).collect();
    let mut st = conn.prepare_cached(
        "SELECT gm_thrid, gm_msgid, id, received_at FROM messages WHERE id IN (SELECT value FROM json_each(?1))",
    )?;
    let rows = st.query_map([json_ids(&rowids)], |r| {
        Ok((r.get::<_, i64>(0)?, (0.0, r.get(3)?, r.get(1)?, r.get(2)?)))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Phase 2b: `snippet()` for the given message rowids only, hits wrapped in `\u{1}` / `\u{2}`.
/// `+rowid`: one pass over the hit list; a pushed-down `rowid IN` re-runs the MATCH per id.
fn excerpts(conn: &Connection, words: &str, rowids: &[i64]) -> DbResult<HashMap<i64, String>> {
    let mut stmt = conn.prepare_cached(
        "SELECT rowid, snippet(messages_fts, 3, char(1), char(2), '…', 16) FROM messages_fts
         WHERE messages_fts MATCH ?1 AND +rowid IN (SELECT value FROM json_each(?2))",
    )?;
    let rows = stmt.query_map(rusqlite::params![words, json_ids(rowids)], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Integer ids as a JSON array (bound as one parameter, read with `json_each`).
fn json_ids(ids: &[i64]) -> String {
    let parts: Vec<String> = ids.iter().map(i64::to_string).collect();
    format!("[{}]", parts.join(","))
}

/// Search results with the ladder step that produced them (1 = exact).
#[derive(Debug, Clone, PartialEq)]
pub struct Ladder {
    pub hits: Vec<SearchHit>,
    /// 1 all words in one message (last word prefix); 2 all words somewhere in the thread;
    /// 3 every word as prefix, compound parts or a word ending in it; 4 any word; 5 steps 1-3
    /// with a misspelt word corrected (fix3, see [`Ranked::fixed`]). Empty `hits`: 1.
    pub step: u8,
    /// Step 5: (typed word, word searched instead).
    pub fixed: Vec<(String, String)>,
}

/// Thread ids of a search in result order, and how to pick each thread's best message
/// (fix2: a result list pages through these, see `search_snap`).
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Ranked {
    pub ids: Vec<i64>,
    /// Ladder step (see [`Ladder::step`]).
    pub step: u8,
    /// `MATCH` expression of the step (empty: no words).
    words: String,
    /// Positive message conditions must hold on the best message.
    use_msg: bool,
    /// Step 5 (fix3): (typed word, word searched instead), one edit each.
    pub fixed: Vec<(String, String)>,
    /// fix3: thread -> its best message rowid, when phase 1 already knew it ([`top_bound`]);
    /// [`hydrate`] then skips [`best_messages`]. Not stored with a snapshot.
    #[serde(skip)]
    best: HashMap<i64, i64>,
}

impl Ranked {
    fn none() -> Self {
        Ranked {
            ids: Vec::new(),
            step: 1,
            words: String::new(),
            use_msg: true,
            fixed: Vec::new(),
            best: HashMap::new(),
        }
    }
}

/// How a ladder step finds its threads.
enum Plan {
    /// Words from the query itself (step 1).
    Query,
    /// This `MATCH` expression for the query's words (step 3: prefixes, compound splits).
    Expr(String),
    /// `MATCH` expressions per word: `true` = all of them in the thread, `false` = any.
    Terms(Vec<String>, bool),
}

/// Whether `words` match more than [`PRUNE_FROM`] messages.
fn over_cap(conn: &Connection, words: &str) -> DbResult<bool> {
    over(conn, words, PRUNE_FROM)
}

/// Phase 1 ids for one `MATCH` expression. Very common words (`best`): only the messages that
/// can reach the first `limit` get `bm25` ([`since_bound`]), else the best `bm25` first
/// ([`top_bound`]); exact either way.
#[allow(clippy::too_many_arguments)]
fn best_ids(
    conn: &Connection,
    base: &Sql,
    q: &Query,
    me: &[String],
    now: i64,
    limit: i64,
    words: &str,
    ids_of: &dyn Fn((String, Vec<Value>)) -> DbResult<Vec<i64>>,
) -> DbResult<Found> {
    let mut since = None;
    if q.sort == Sort::Best && !words.is_empty() && over_cap(conn, words)? {
        let f_max = newest_factor(conn, now)?;
        // A date cutoff needs recent mail (recency factor well above 1); without it the probe
        // of [`since_bound`] only costs time.
        if f_max >= SINCE_FROM {
            since = since_bound(conn, base, q, me, now, limit, words)?;
        }
        if since.is_none()
            && let Some(found) = top_bound(conn, base, q, me, now, limit, words)?
        {
            return Ok(found);
        }
    }
    let ids = ids_of(phase1(
        base.fresh(),
        q,
        me,
        now,
        limit,
        words,
        since.as_ref(),
    ))?;
    Ok((ids, HashMap::new()))
}

/// One step's thread ids (phase 1), with the words and message rule for [`hydrate`].
#[allow(clippy::too_many_arguments)]
fn rank_step(
    conn: &Connection,
    base: &Sql,
    q: &Query,
    me: &[String],
    now: i64,
    limit: i64,
    plan: &Plan,
    step: u8,
) -> DbResult<Ranked> {
    let ids_of = |(sql, vals): (String, Vec<Value>)| -> DbResult<Vec<i64>> {
        Ok(conn
            .prepare(&sql)?
            .query_map(params_from_iter(vals), |r| r.get(0))?
            .collect::<Result<_, _>>()?)
    };
    let mut known = HashMap::new();
    let (ids, words, use_msg) = match plan {
        Plan::Query | Plan::Expr(_) => {
            let words = match plan {
                Plan::Expr(e) => e.clone(),
                _ => query_expr(conn, q)?,
            };
            let (ids, best) = best_ids(conn, base, q, me, now, limit, &words, &ids_of)?;
            known = best;
            (ids, words, true)
        }
        Plan::Terms(terms, all_terms) => {
            // A word nothing contains: all-of cannot match; any-of skips it.
            let mut live = Vec::new();
            for t in terms {
                let hit = conn
                    .prepare_cached(
                        "SELECT 1 FROM messages_fts WHERE messages_fts MATCH ?1 LIMIT 1",
                    )?
                    .exists([t])?;
                if hit {
                    live.push(t.clone());
                } else if *all_terms {
                    return Ok(Ranked::none());
                }
            }
            if live.is_empty() {
                return Ok(Ranked::none());
            }
            // fix3: any-of: words in more than half of all messages get no weight from `bm25`
            // (FTS5 clamps their IDF to ~0) and only inflate the matched-word count; they are
            // dropped while a rarer word is left (all common: the rarest one stays).
            if !*all_terms && live.len() > 1 {
                let total: i64 =
                    conn.query_row("SELECT count(*) FROM messages", [], |r| r.get(0))?;
                let mut rare = Vec::new();
                for t in &live {
                    if !over(conn, t, total / 2)? {
                        rare.push(t.clone());
                    }
                }
                if rare.is_empty() {
                    let mut by_n = Vec::new();
                    for t in &live {
                        let n: i64 = conn
                            .prepare_cached(
                                "SELECT count(*) FROM messages_fts WHERE messages_fts MATCH ?1",
                            )?
                            .query_row([t], |r| r.get(0))?;
                        by_n.push((n, t.clone()));
                    }
                    by_n.sort();
                    rare.push(by_n.remove(0).1);
                }
                live = rare;
            }
            // fix3: any-of with one live word and no message conditions = that word's `best`
            // ranking (thread score = its best message), so the step-1 cutoffs apply.
            if !*all_terms && live.len() == 1 && base.fresh().parts(q, me, now).msg.is_empty() {
                let words = format!("({})", live[0]);
                let (ids, best) = best_ids(conn, base, q, me, now, limit, &words, &ids_of)?;
                return Ok(Ranked {
                    ids,
                    step,
                    words,
                    use_msg: false,
                    fixed: Vec::new(),
                    best,
                });
            }
            let ids = ids_of(phase1_terms(
                base.fresh(),
                q,
                me,
                now,
                limit,
                &live,
                *all_terms,
            ))?;
            (ids, format!("({})", live.join(" OR ")), false)
        }
    };
    Ok(Ranked {
        ids,
        step,
        words,
        use_msg,
        fixed: Vec::new(),
        best: known,
    })
}

/// Phase 2 for `ids` (in that order): best message, excerpt and thread row of each. With
/// `recheck`, threads that no longer meet the query's thread conditions (trashed, moved out of
/// an `in:` scope) are left out.
pub fn hydrate(
    conn: &Connection,
    q: &Query,
    me: &[String],
    now: i64,
    r: &Ranked,
    ids: &[i64],
    recheck: bool,
) -> DbResult<Vec<SearchHit>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let base = Sql::new(conn, q, me)?;
    let mut ids_json = json_ids(ids);
    let mut ids = ids.to_vec();
    if recheck {
        let mut s = base.fresh();
        let p = s.parts(q, me, now);
        let idl = s.p(ids_json.clone());
        let sql = format!(
            "SELECT t.gm_thrid FROM threads t WHERE t.gm_thrid IN (SELECT value FROM json_each({idl})) AND {}",
            all(&p.thread)
        );
        let live: std::collections::HashSet<i64> = conn
            .prepare(&sql)?
            .query_map(params_from_iter(s.vals), |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        ids.retain(|id| live.contains(id));
        ids_json = json_ids(&ids);
    }
    let words = &r.words;
    let best = if !words.is_empty() && ids.iter().all(|id| r.best.contains_key(id)) {
        known_best(conn, &ids, &r.best)?
    } else {
        best_messages(conn, base.fresh(), q, me, now, &ids_json, words, r.use_msg)?
    };
    let mut excerpts = if words.is_empty() {
        HashMap::new()
    } else {
        let rowids: Vec<i64> = best.values().map(|b| b.3).collect();
        excerpts(conn, words, &rowids)?
    };
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {THREAD_COLS} FROM threads t WHERE t.gm_thrid IN (SELECT value FROM json_each(?1))"
    ))?;
    let mut threads: HashMap<i64, ThreadRow> = stmt
        .query_map([ids_json], ThreadRow::from_row)?
        .map(|r| r.map(|t| (t.gm_thrid, t)))
        .collect::<Result<_, _>>()?;
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        let (Some(thread), Some(&(_, _, gm_msgid, rowid))) = (threads.remove(&id), best.get(&id))
        else {
            continue;
        };
        out.push(SearchHit {
            thread,
            gm_msgid,
            excerpt: excerpts.remove(&rowid).unwrap_or_default(),
        });
    }
    Ok(out)
}

/// Search with operators. `me` = my addresses (lowercase or not), `now` = unix seconds.
/// Empty queries return nothing. Exact matching only (ladder step 1).
///
/// Phase 1 picks up to `limit` thread ids ([`phase1`]); phase 2 picks the best message of
/// each and computes `snippet()` for those messages only.
pub fn search(
    conn: &Connection,
    q: &Query,
    me: &[String],
    now: i64,
    limit: i64,
) -> DbResult<Vec<SearchHit>> {
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let base = Sql::new(conn, q, me)?;
    let r = rank_step(conn, &base, q, me, now, limit, &Plan::Query, 1)?;
    hydrate(conn, q, me, now, &r, &r.ids, false)
}

/// [`search`], and when it finds nothing, looser matches (see [`Ladder::step`]): the first
/// step that returns something wins. Only for queries with words and without `OR`.
pub fn search_ladder(
    conn: &Connection,
    q: &Query,
    me: &[String],
    now: i64,
    limit: i64,
) -> DbResult<Ladder> {
    let r = rank(conn, q, me, now, limit)?;
    let hits = hydrate(conn, q, me, now, &r, &r.ids, false)?;
    let (step, fixed) = if hits.is_empty() {
        (1, Vec::new())
    } else {
        (r.step, r.fixed)
    };
    Ok(Ladder { hits, step, fixed })
}

/// Phase 1 of [`search_ladder`]: up to `limit` thread ids of the first step that finds any.
pub fn rank(conn: &Connection, q: &Query, me: &[String], now: i64, limit: i64) -> DbResult<Ranked> {
    rank_from(conn, q, me, now, limit, true)
}

/// `q` with each typed word of `pairs` (any case) replaced by its correction.
fn corrected_query(q: &Query, pairs: &[(String, String)]) -> Query {
    let mut q = q.clone();
    for c in &mut q.clauses {
        if !c.neg
            && let Cond::Text { text, .. } = &mut c.cond
            && let Some((_, to)) = pairs
                .iter()
                .find(|(from, _)| text.eq_ignore_ascii_case(from))
        {
            *text = to.clone();
        }
    }
    q
}

/// The ladder; `full` = also the typo step (5) and step 4. The corrected query runs steps 1-3
/// only: a correction that still needs "any of the words" is no better than step 4 itself.
fn rank_from(
    conn: &Connection,
    q: &Query,
    me: &[String],
    now: i64,
    limit: i64,
    full: bool,
) -> DbResult<Ranked> {
    if q.is_empty() {
        return Ok(Ranked::none());
    }
    let base = Sql::new(conn, q, me)?;
    let r = rank_step(conn, &base, q, me, now, limit, &Plan::Query, 1)?;
    if !r.ids.is_empty() {
        return Ok(r);
    }
    let miss = r;
    let words: Vec<(&String, bool)> = q
        .clauses
        .iter()
        .filter(|c| !c.neg)
        .filter_map(|c| match &c.cond {
            Cond::Text { text, prefix } => Some((text, *prefix)),
            _ => None,
        })
        .collect();
    let has_any = q.clauses.iter().any(|c| matches!(c.cond, Cond::Any(_)));
    if words.is_empty() || has_any {
        return Ok(miss);
    }
    let is_phrase = |t: &str| t.split_whitespace().count() > 1;
    let term = |t: &str, prefix: bool| fts_text(t, prefix);
    if words.len() >= 2 {
        let terms = words.iter().map(|(t, p)| term(t, *p)).collect();
        let r = rank_step(conn, &base, q, me, now, limit, &Plan::Terms(terms, true), 2)?;
        if !r.ids.is_empty() {
            return Ok(r);
        }
    }
    let mut loose = Loose::default();
    for (t, _) in &words {
        if is_phrase(t) {
            continue;
        }
        let w = t.to_lowercase();
        if let Some(sp) = search_compound::split(conn, &w)? {
            loose.splits.insert(w.clone(), sp);
        }
        let tails = vocab_words::ending_in(conn, &w, MAX_TAILS)?;
        if !tails.is_empty() {
            loose.tails.insert(w, tails);
        }
    }
    if !loose.splits.is_empty()
        || !loose.tails.is_empty()
        || words.iter().any(|(t, p)| !p && !is_phrase(t))
    {
        let mut q3 = q.clone();
        for c in &mut q3.clauses {
            if !c.neg
                && let Cond::Text { text, prefix } = &mut c.cond
                && !is_phrase(text)
            {
                *prefix = true;
            }
        }
        loose.joins = find_joins(conn, &fts_items(&q3))?;
        let expr = Plan::Expr(match_expr_with(&q3, &loose));
        let r = rank_step(conn, &base, &q3, me, now, limit, &expr, 3)?;
        if !r.ids.is_empty() {
            return Ok(r);
        }
    }
    if !full {
        return Ok(miss);
    }
    // fix3, typo step: words that match nothing, one edit away from an index word. Before
    // step 4, so `invocie meeting` finds `invoice meeting` rather than any mail with `meeting`.
    let pairs = search_suggest::one_edit(conn, q)?;
    if !pairs.is_empty() {
        let mut r = rank_from(conn, &corrected_query(q, &pairs), me, now, limit, false)?;
        if !r.ids.is_empty() {
            r.step = 5;
            r.fixed = pairs;
            return Ok(r);
        }
    }
    if words.len() >= 2 {
        let terms = words.iter().map(|(t, _)| term(t, !is_phrase(t))).collect();
        let r = rank_step(
            conn,
            &base,
            q,
            me,
            now,
            limit,
            &Plan::Terms(terms, false),
            4,
        )?;
        if !r.ids.is_empty() {
            return Ok(r);
        }
    }
    Ok(miss)
}

/// The single-query implementation before v20 (reference for the equivalence tests).
#[cfg(test)]
mod old {
    use std::collections::HashMap;

    use rusqlite::{Connection, params_from_iter};

    use super::super::DbResult;
    use super::super::categories::{self, Category};
    use super::super::search_query::{Cond, Query, Sort};
    use super::super::threads::{SearchHit, THREAD_COLS, ThreadRow};
    use super::{Sql, fts_term};

    pub fn search(
        conn: &Connection,
        q: &Query,
        me: &[String],
        now: i64,
        limit: i64,
    ) -> DbResult<Vec<SearchHit>> {
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let mut s = Sql {
            vals: Vec::new(),
            cats: HashMap::new(),
        };
        for c in &q.clauses {
            if let Cond::Category(v) = &c.cond
                && !s.cats.contains_key(v)
            {
                let addrs = categories::addrs_in_category(conn, me, v.parse::<Category>().ok())?;
                s.cats.insert(v.clone(), addrs);
            }
        }
        let words: Vec<String> = q
            .clauses
            .iter()
            .filter(|c| !c.neg && matches!(c.cond, Cond::Text { .. }))
            .map(|c| fts_term(&c.cond))
            .collect();
        let mut where_: Vec<String> = Vec::new();
        let (from, excerpt, rank) = if words.is_empty() {
            ("messages m", "''", "0")
        } else {
            where_.push(format!("messages_fts MATCH {}", s.p(words.join(" "))));
            (
                "messages_fts JOIN messages m ON m.id = messages_fts.rowid",
                "snippet(messages_fts, 3, '', '', '…', 16)",
                "bm25(messages_fts)",
            )
        };
        for c in &q.clauses {
            let text = matches!(c.cond, Cond::Text { .. });
            if !c.neg && text {
                continue;
            }
            let sql = if !c.cond.per_message() {
                let t = s.thread_cond(&c.cond);
                if c.neg { format!("NOT ({t})") } else { t }
            } else if c.neg {
                let m2 = s.msg_cond(&c.cond, "m2", me, now);
                format!(
                    "NOT EXISTS (SELECT 1 FROM messages m2 WHERE m2.gm_thrid = t.gm_thrid AND {m2})"
                )
            } else {
                s.msg_cond(&c.cond, "m", me, now)
            };
            where_.push(sql);
        }
        if q.scopes.is_empty() {
            where_.push("t.trashed_at IS NULL".into());
        } else {
            let ors: Vec<String> = q.scopes.iter().map(|sc| s.scope(*sc, me)).collect();
            where_.push(format!("({})", ors.join(" OR ")));
        }
        let order = match (q.sort, words.is_empty()) {
            (Sort::Oldest, _) => "t.last_message_at ASC, t.gm_thrid ASC",
            _ => "t.last_message_at DESC, t.gm_thrid DESC",
        };
        let lim = s.p(limit);
        let sql = format!(
            "WITH hits AS (
            SELECT m.gm_thrid, m.gm_msgid, {excerpt} AS excerpt, {rank} AS rank, m.received_at
            FROM {from} JOIN threads t ON t.gm_thrid = m.gm_thrid
            WHERE {w}
        ), best AS (
            SELECT gm_thrid, gm_msgid, excerpt, rank,
                   ROW_NUMBER() OVER (PARTITION BY gm_thrid ORDER BY rank, received_at DESC) AS rn
            FROM hits
        )
        SELECT {THREAD_COLS}, b.gm_msgid AS hit_msgid, b.excerpt AS excerpt
        FROM best b JOIN threads t ON t.gm_thrid = b.gm_thrid
        WHERE b.rn = 1
        ORDER BY {order}
        LIMIT {lim}",
            w = where_.join(" AND "),
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(s.vals), |r| {
            Ok(SearchHit {
                thread: ThreadRow::from_row(r)?,
                gm_msgid: r.get("hit_msgid")?,
                excerpt: r.get("excerpt")?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::search_query::parse;
    use crate::db::threads::{NewMessage, upsert_message};
    use crate::db::{Container, Db};

    const DAY: i64 = 86_400;
    const NOW: i64 = 1_000 * DAY;

    #[allow(clippy::too_many_arguments)]
    fn m(
        id: i64,
        thr: i64,
        days_ago: i64,
        from: &str,
        to: &str,
        subject: &str,
        body: &str,
        attach: bool,
    ) -> NewMessage {
        NewMessage {
            gm_msgid: id,
            gm_thrid: thr,
            imap_uid: id as u32,
            message_id_header: format!("<{id}@t>"),
            from_addr: from.into(),
            from_name: from.split('@').next().unwrap_or("").into(),
            to_addrs: vec![to.into()],
            cc_addrs: vec!["cc@x.org".into()],
            subject: subject.into(),
            body_text: body.into(),
            has_attachments: attach,
            received_at: NOW - days_ago * DAY,
            ..Default::default()
        }
    }

    fn fixture(c: &mut Connection) -> DbResult<()> {
        let me = "me@home.org";
        // 1: invoice, feed, 1 day ago, attachment invoice.pdf, unread
        upsert_message(
            c,
            &m(
                1,
                1,
                1,
                "billing@vendor.com",
                me,
                "Invoice 41",
                "please pay the invoice",
                true,
            ),
            Container::Feed,
        )?;
        set_attachment_names(c, 1, &["invoice-41.pdf".into()])?;
        // 2: invoice mention, needs-answer, 40 days ago, read, label Work
        upsert_message(
            c,
            &m(
                2,
                2,
                40,
                "ann@corp.com",
                me,
                "Budget",
                "the invoice is attached later",
                false,
            ),
            Container::NeedsAnswer,
        )?;
        c.execute("UPDATE threads SET unread_count = 0 WHERE gm_thrid = 2", [])?;
        c.execute(
            "INSERT INTO thread_labels (gm_thrid, label) VALUES (2, 'Work Stuff')",
            [],
        )?;
        // 3: sent by me, done, 400 days ago
        upsert_message(
            c,
            &m(
                3,
                3,
                400,
                me,
                "bob@x.org",
                "Lunch",
                "lunch invoice friday",
                false,
            ),
            Container::Done,
        )?;
        // 4: trashed invoice; 5: reported spam invoice
        upsert_message(
            c,
            &m(
                4,
                4,
                2,
                "x@spam.biz",
                me,
                "Invoice now",
                "invoice invoice invoice",
                false,
            ),
            Container::Feed,
        )?;
        upsert_message(
            c,
            &m(5, 5, 3, "y@spam.biz", me, "Invoice prize", "invoice", false),
            Container::Feed,
        )?;
        c.execute(
            "UPDATE threads SET trashed_at = 1, trash_dest = 'trash' WHERE gm_thrid = 4",
            [],
        )?;
        c.execute(
            "UPDATE threads SET trashed_at = 1, trash_dest = 'junk' WHERE gm_thrid = 5",
            [],
        )?;
        c.execute("UPDATE threads SET pinned = 1 WHERE gm_thrid = 3", [])?;
        Ok(())
    }

    fn ids(c: &Connection, q: &str) -> Vec<i64> {
        // Date order (the default for text is `best`, tested in tests/search_quality.rs).
        let q = if q.contains("sort:") {
            q.to_string()
        } else {
            format!("sort:newest {q}")
        };
        search(c, &parse(&q), &["Me@Home.org".into()], NOW, 50)
            .unwrap()
            .into_iter()
            .map(|h| h.thread.gm_thrid)
            .collect()
    }

    #[test]
    fn operators_select_threads() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            fixture(c)?;
            // Default: newest first, trash and spam excluded.
            assert_eq!(ids(c, "invoice"), vec![1, 2, 3]);
            assert_eq!(ids(c, "invoice sort:oldest"), vec![3, 2, 1]);
            assert_eq!(ids(c, "invoice sort:best").len(), 3);
            assert_eq!(ids(c, "inv"), vec![1, 2, 3], "last word is a prefix");
            assert_eq!(ids(c, "\"invoice is attached\""), vec![2]);
            assert_eq!(ids(c, "invoice -lunch"), vec![1, 2]);
            assert_eq!(ids(c, "in:trash"), vec![4]);
            assert_eq!(ids(c, "in:spam invoice"), vec![5]);
            assert_eq!(ids(c, "in:anywhere invoice"), vec![1, 4, 5, 2, 3]);
            assert_eq!(ids(c, "in:inbox"), vec![1, 2]);
            assert_eq!(ids(c, "in:archive"), vec![3]);
            assert_eq!(ids(c, "in:feed in:needs-answer"), vec![1, 2]);
            assert_eq!(ids(c, "in:sent"), vec![3]);
            assert_eq!(ids(c, "from:me"), vec![3]);
            assert_eq!(ids(c, "-from:me"), vec![1, 2]);
            assert_eq!(ids(c, "from:ann"), vec![2]);
            assert_eq!(ids(c, "to:bob"), vec![3]);
            assert_eq!(ids(c, "to:me"), vec![1, 2]);
            assert_eq!(ids(c, "cc:cc@x"), vec![1, 2, 3]);
            assert_eq!(ids(c, "subject:budget"), vec![2]);
            assert_eq!(ids(c, "label:work-stuff"), vec![2]);
            assert_eq!(ids(c, "label:\"work stuff\""), vec![2]);
            assert_eq!(ids(c, "has:attachment"), vec![1]);
            assert_eq!(ids(c, "filename:pdf"), vec![1]);
            c.execute("UPDATE messages SET size = 2000000 WHERE gm_thrid = 2", [])?;
            c.execute("UPDATE messages SET size = 500 WHERE gm_thrid = 1", [])?;
            assert_eq!(ids(c, "larger:1M"), vec![2]);
            assert_eq!(ids(c, "size:1m"), vec![2]);
            assert_eq!(ids(c, "smaller:1k"), vec![1]);
            assert_eq!(ids(c, "invoice -larger:1M"), vec![1, 3]);
            assert_eq!(ids(c, "is:unread"), vec![1, 3]);
            assert_eq!(ids(c, "is:read"), vec![2]);
            assert_eq!(ids(c, "is:starred"), vec![3]);
            assert_eq!(ids(c, "newer_than:7d"), vec![1]);
            assert_eq!(ids(c, "older_than:1m"), vec![2, 3]);
            assert_eq!(ids(c, "older_than:1y"), vec![3]);
            let day = |d: i64| {
                let t = NOW - d * DAY;
                let (y, mo, da) = civil(t / DAY);
                format!("{y:04}-{mo:02}-{da:02}")
            };
            assert_eq!(ids(c, &format!("after:{}", day(40))), vec![1, 2]);
            assert_eq!(ids(c, &format!("before:{}", day(40))), vec![3]);
            assert!(ids(c, "nothinglikethis").is_empty());
            assert!(ids(c, "").is_empty());
            assert!(ids(c, "sort:oldest").is_empty());
            // Odd input never errors.
            assert!(ids(c, r#""(AND NEAR* OR - %_\"#).is_empty());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn category_operator_resolves_sender_addresses() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            fixture(c)?;
            assert_eq!(ids(c, "category:finance"), vec![1]);
            assert_eq!(ids(c, "category:none"), vec![2]);
            assert_eq!(ids(c, "-category:finance"), vec![2, 3]);
            assert!(ids(c, "category:travel").is_empty());
            categories::set(c, &["@corp.com".into()], Category::Health)?;
            assert_eq!(ids(c, "category:health"), vec![2]);
            assert!(ids(c, "category:none").is_empty());
            assert_eq!(ids(c, "category:health invoice"), vec![2]);
            Ok(())
        })
        .unwrap();
    }

    /// More threads with several messages each, for comparing the old and new queries.
    fn more(c: &mut Connection) -> DbResult<()> {
        let me = "me@home.org";
        let rows = [
            // (msgid, thread, days ago, from, to, subject, body, attachment)
            (
                10,
                10,
                30,
                "ann@corp.com",
                me,
                "Invoice draft",
                "invoice draft one",
                false,
            ),
            (
                11,
                10,
                20,
                me,
                "ann@corp.com",
                "Re: Invoice draft",
                "thanks for the invoice",
                true,
            ),
            (
                12,
                10,
                10,
                "ann@corp.com",
                me,
                "Re: Invoice draft",
                "invoice invoice final",
                false,
            ),
            (
                13,
                11,
                5,
                "news@letter.io",
                me,
                "Weekly news",
                "lunch deals and more",
                false,
            ),
            (
                14,
                11,
                4,
                "news@letter.io",
                me,
                "Weekly news",
                "invoice reminder for lunch",
                false,
            ),
            (
                15,
                12,
                15,
                "bob@x.org",
                me,
                "Photos",
                "holiday photos attached",
                true,
            ),
            (
                16,
                12,
                14,
                me,
                "bob@x.org",
                "Re: Photos",
                "nice photos",
                false,
            ),
            (
                17,
                13,
                60,
                "billing@vendor.com",
                me,
                "Invoice 40",
                "please pay invoice 40",
                true,
            ),
            (
                18,
                14,
                7,
                "carol@corp.com",
                me,
                "Plans",
                "budget plans for friday",
                false,
            ),
            (
                19,
                14,
                6,
                me,
                "carol@corp.com",
                "Re: Plans",
                "friday works, invoice later",
                false,
            ),
        ];
        let conts = [
            (10, Container::NeedsAnswer),
            (11, Container::Feed),
            (12, Container::Waiting),
            (13, Container::PaperTrail),
            (14, Container::Done),
        ];
        for (id, thr, d, from, to, sub, body, att) in rows {
            let cont = conts.iter().find(|x| x.0 == thr).unwrap().1;
            upsert_message(c, &m(id, thr, d, from, to, sub, body, att), cont)?;
        }
        set_attachment_names(c, 11, &["invoice-draft.docx".into()])?;
        set_attachment_names(c, 15, &["beach.jpg".into(), "hills.png".into()])?;
        set_attachment_names(c, 17, &["invoice-40.pdf".into()])?;
        c.execute(
            "UPDATE threads SET unread_count = 0 WHERE gm_thrid IN (12, 14)",
            [],
        )?;
        c.execute(
            "INSERT INTO thread_labels (gm_thrid, label) VALUES (10, 'Work Stuff'), (12, 'Family')",
            [],
        )?;
        c.execute("UPDATE threads SET pinned = 1 WHERE gm_thrid = 12", [])?;
        c.execute("UPDATE threads SET muted = 1 WHERE gm_thrid = 11", [])?;
        c.execute(
            "UPDATE threads SET trashed_at = 2, trash_dest = 'trash' WHERE gm_thrid = 13",
            [],
        )?;
        Ok(())
    }

    const QUERIES: &[&str] = &[
        "invoice",
        "invoice sort:oldest",
        "invoice sort:relevance",
        "inv",
        "lunch",
        "photos",
        "\"invoice is attached\"",
        "invoice -lunch",
        "invoice lunch",
        "invoice -from:me",
        "invoice from:me",
        "invoice from:ann",
        "invoice has:attachment",
        "invoice filename:pdf",
        "invoice is:unread",
        "invoice is:read sort:relevance",
        "invoice label:work-stuff",
        "invoice -label:work-stuff",
        "invoice in:trash",
        "in:spam invoice",
        "in:anywhere invoice",
        "in:anywhere invoice sort:relevance",
        "in:anywhere invoice sort:oldest",
        "in:inbox invoice",
        "in:archive",
        "in:feed in:needs-answer",
        "in:sent",
        "in:sent invoice",
        "in:trash",
        "in:spam",
        "in:anywhere",
        "in:anywhere sort:oldest",
        "from:me",
        "-from:me",
        "from:ann",
        "from:ann sort:oldest",
        "from:me is:unread",
        "from:x is:unread",
        "to:bob",
        "to:me",
        "-to:me",
        "cc:cc@x",
        "subject:budget",
        "subject:invoice",
        "-subject:invoice",
        "label:work-stuff",
        "label:\"work stuff\"",
        "-label:family",
        "has:attachment",
        "-has:attachment",
        "has:attachment sort:oldest",
        "has:attachment sort:relevance",
        "filename:pdf",
        "filename:invoice",
        "-filename:jpg",
        "is:unread",
        "is:read",
        "is:starred",
        "is:muted",
        "-is:muted",
        "newer_than:7d",
        "older_than:1m",
        "older_than:1y",
        "newer_than:30d from:ann",
        "category:finance",
        "category:none",
        "-category:finance",
        "category:finance invoice",
        "nothinglikethis",
        "-invoice",
        "-invoice -lunch",
        "sort:oldest",
        "",
        r#""(AND NEAR* OR - %_\"#,
    ];

    #[test]
    fn new_search_matches_old() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            fixture(c)?;
            more(c)?;
            let me = ["Me@Home.org".to_string()];
            let mut nonempty = 0;
            for q in QUERIES {
                let mut pq = parse(q);
                // The old code ordered by date (or unweighted bm25); `best` is new.
                if pq.sort == Sort::Best {
                    pq.sort = Sort::Newest;
                }
                for limit in [50, 3, 1] {
                    let want = old::search(c, &pq, &me, NOW, limit)?;
                    let got = search(c, &pq, &me, NOW, limit)?;
                    let threads = |h: &[SearchHit]| -> Vec<ThreadRow> {
                        h.iter().map(|x| x.thread.clone()).collect()
                    };
                    assert_eq!(threads(&got), threads(&want), "query {q:?} limit {limit}");
                    if limit == 50 && !want.is_empty() {
                        nonempty += 1;
                    }
                }
            }
            assert!(nonempty > 50, "fixture too thin: {nonempty}");
            Ok(())
        })
        .unwrap();
    }

    /// `EXPLAIN QUERY PLAN` details of the id query (phase 1).
    fn plan(c: &Connection, q: &str) -> Vec<String> {
        let me = ["me@home.org".to_string()];
        let pq = parse(q);
        let s = Sql::new(c, &pq, &me).unwrap();
        let w = match_expr(&pq);
        let (sql, vals) = phase1(s, &pq, &me, NOW, 100, &w, None);
        let mut stmt = c.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
        stmt.query_map(params_from_iter(vals), |r| r.get::<_, String>(3))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    #[test]
    fn operator_only_queries_start_from_the_thread_date_index() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            fixture(c)?;
            more(c)?;
            for q in [
                "from:x is:unread",
                "has:attachment",
                "from:ann",
                "to:bob subject:plans",
                "filename:pdf",
                "is:unread",
                "-from:me label:work",
                "newer_than:7d sort:oldest",
            ] {
                let p = plan(c, q);
                let all = p.join(" | ");
                assert!(
                    p.iter().any(|d| d.contains("idx_threads_date_live")),
                    "{q}: {all}"
                );
                for d in &p {
                    let bare = d.starts_with("SCAN ") && !d.contains(" USING ");
                    assert!(!bare, "{q}: full scan in {all}");
                    assert!(!d.contains("SCAN m ") && d != "SCAN m", "{q}: {all}");
                }
            }
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn text_queries_rank_in_phase_one_only_for_best() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            fixture(c)?;
            let me = ["me@home.org".to_string()];
            for (q, rank) in [("invoice", true), ("invoice sort:newest", false)] {
                let pq = parse(q);
                let w = match_expr(&pq);
                let (sql, _) = phase1(Sql::new(c, &pq, &me)?, &pq, &me, NOW, 100, &w, None);
                assert!(!sql.contains("snippet("), "{q}: {sql}");
                assert_eq!(sql.contains("bm25("), rank, "{q}: {sql}");
            }
            Ok(())
        })
        .unwrap();
    }

    /// fix2: `best` with a cutoff ([`since_bound`]) returns exactly the threads and order of a full
    /// ranking, for any limit and with thread / message conditions.
    #[test]
    fn pruned_best_equals_full_ranking() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            random_corpus(c)?;
            let me = ["me@home.org".to_string()];
            let mut cut = false;
            for q in [
                "walrus",
                "walrus from:a@x.org",
                "walrus is:unread",
                "alpha walrus",
                "alpha",
                "walrus OR narwhal",
            ] {
                let pq = parse(q);
                let w = match_expr(&pq);
                let base = Sql::new(c, &pq, &me)?;
                for limit in [1, 3, 10, 40, 200] {
                    let run = |since: Option<&Cutoff>| -> DbResult<Vec<i64>> {
                        let (sql, vals) = phase1(base.fresh(), &pq, &me, NOW, limit, &w, since);
                        Ok(c.prepare(&sql)?
                            .query_map(params_from_iter(vals), |r| r.get(0))?
                            .collect::<Result<_, _>>()?)
                    };
                    let since = since_bound(c, &base, &pq, &me, NOW, limit, &w)?;
                    assert_eq!(
                        run(since.as_ref())?,
                        run(None)?,
                        "{q} limit {limit} since {since:?}"
                    );
                    cut |= since.is_some();
                }
            }
            assert!(cut, "some query takes the cutoff path");
            Ok(())
        })
        .unwrap();
    }

    /// fix3: with all mail old (no date cutoff), [`top_bound`] and the one-word step 4 return
    /// exactly the threads and order of a full ranking.
    #[test]
    fn top_bound_and_step_four_equal_full_ranking() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            random_corpus(c)?;
            let me = ["me@home.org".to_string()];
            let late = NOW + 3 * 365 * 86_400;
            let mut decided = 0;
            for q in [
                "walrus",
                "walrus from:a@x.org",
                "walrus is:unread",
                "alpha walrus",
                "alpha",
                "walrus OR narwhal",
            ] {
                let pq = parse(q);
                let w = match_expr(&pq);
                let base = Sql::new(c, &pq, &me)?;
                for now in [NOW, late] {
                    for limit in [1, 3, 10, 40, 200] {
                        let (sql, vals) = phase1(base.fresh(), &pq, &me, now, limit, &w, None);
                        let full: Vec<i64> = c
                            .prepare(&sql)?
                            .query_map(params_from_iter(vals), |r| r.get(0))?
                            .collect::<Result<_, _>>()?;
                        if let Some(ids) = top_bound(c, &base, &pq, &me, now, limit, &w)? {
                            assert_eq!(ids.0, full, "{q} limit {limit} now {now}");
                            decided += 1;
                        }
                    }
                }
            }
            assert!(decided > 20, "top_bound decides most cases ({decided})");
            // Step 4, one live word: the `best` path equals the any-word ranking of all matches.
            for (q, now) in [
                ("walrus zzzq", NOW),
                ("walrus zzzq", late),
                ("alpha zzzq is:unread", late),
            ] {
                let pq = parse(q);
                let base = Sql::new(c, &pq, &me)?;
                let t = vec![fts_text("walrus", true)];
                let t = if q.starts_with("alpha") {
                    vec![fts_text("alpha", true)]
                } else {
                    t
                };
                for limit in [1, 10, 200] {
                    let (sql, vals) = phase1_terms(base.fresh(), &pq, &me, now, limit, &t, false);
                    let full: Vec<i64> = c
                        .prepare(&sql)?
                        .query_map(params_from_iter(vals), |r| r.get(0))?
                        .collect::<Result<_, _>>()?;
                    let terms = vec![t[0].clone(), fts_text("zzzq", true)];
                    let r = rank_step(
                        c,
                        &base,
                        &pq,
                        &me,
                        now,
                        limit,
                        &Plan::Terms(terms, false),
                        4,
                    )?;
                    assert_eq!(r.ids, full, "{q} limit {limit}");
                }
            }
            Ok(())
        })
        .unwrap();
    }

    fn random_corpus(c: &mut Connection) -> DbResult<()> {
        {
            let mut x: u64 = 7;
            let mut rnd = |n: u64| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x % n
            };
            let fill = ["alpha", "beta", "gamma", "delta", "omega", "sigma", "kappa"];
            for id in 1..=400i64 {
                let thr = 1 + rnd(150) as i64;
                let mut body = String::new();
                for _ in 0..(1 + rnd(30)) {
                    body.push_str(fill[rnd(7) as usize]);
                    body.push(' ');
                }
                for _ in 0..rnd(4) {
                    body.push_str("walrus ");
                }
                if id % 150 == 0 {
                    // Two rare-word messages (ranked in full by the cutoff).
                    body.push_str("narwhal narwhal ");
                }
                let subject = if rnd(6) == 0 { "Walrus news" } else { "Notes" };
                let from = if rnd(3) == 0 { "a@x.org" } else { "b@y.org" };
                let mut msg = m(
                    id,
                    thr,
                    rnd(400) as i64,
                    from,
                    "me@home.org",
                    subject,
                    &body,
                    false,
                );
                msg.is_read = rnd(2) == 0;
                upsert_message(c, &msg, Container::Feed)?;
            }
            crate::db::trash::trash(c, 5)?;
        }
        Ok(())
    }

    /// Unix day → (y, m, d) for building date operators in tests.
    fn civil(z: i64) -> (i64, i64, i64) {
        let z = z + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        (yoe + era * 400 + i64::from(m <= 2), m, d)
    }
}
