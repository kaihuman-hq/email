//! Run a parsed search query ([`super::search_query`]) against SQLite: FTS for words and
//! phrases, SQL conditions for operators, one hit per thread, ordered by the query's sort.
//!
//! Positive message conditions (`from:`, `to:`, `cc:`, `subject:`, `filename:`,
//! `has:attachment`, dates, words) must hold for one message of the thread; negated ones
//! exclude the thread when any message matches. `is:` / `label:` / `in:` are thread state.

use std::collections::HashMap;

use rusqlite::types::Value;
use rusqlite::{Connection, params_from_iter};

use super::DbResult;
use super::categories::{self, Category};
use super::search_compound;
use super::search_query::{Clause, Cond, Query, Scope, Sort, fts_text};
use super::threads::{SearchHit, THREAD_COLS, ThreadRow};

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

/// Positive FTS words of the query joined into one `MATCH` expression (empty: no text).
/// Two adjacent plain words may also match as one compound (`kunden nummer` ->
/// `"kundennummer"*` or `"kundensnummer"*`).
fn match_expr(q: &Query) -> String {
    match_expr_split(q, &HashMap::new())
}

/// Longest query (in words) whose adjacent words are also tried as one compound.
const MAX_JOIN_WORDS: usize = 4;

/// [`match_expr`] where a word in `splits` also matches as its two parts (ladder step 3).
fn match_expr_split(q: &Query, splits: &HashMap<String, (String, String)>) -> String {
    let items: Vec<(String, Option<String>)> = q
        .clauses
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
        .collect();
    let base: Vec<String> = items
        .iter()
        .map(|(e, w)| match w.as_ref().and_then(|w| splits.get(w)) {
            Some((h, t)) => format!("({e} OR (\"{h}\"* AND \"{t}\"*))"),
            None => e.clone(),
        })
        .collect();
    let mut alts = vec![base.join(" AND ")];
    // Joins only for short queries (each pair is one more alternative of the whole query).
    let pairs = if items.len() <= MAX_JOIN_WORDS {
        items.len()
    } else {
        0
    };
    for j in 1..pairs {
        if let (Some(a), Some(b)) = (&items[j - 1].1, &items[j].1) {
            let mut v = base.clone();
            v[j - 1] = format!("(\"{a}{b}\"* OR \"{a}s{b}\"*)");
            v.remove(j);
            alts.push(v.join(" AND "));
        }
    }
    if alts.len() == 1 {
        alts.remove(0)
    } else {
        let parts: Vec<String> = alts.iter().map(|a| format!("({a})")).collect();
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
    cap: bool,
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
        let capped = if cap {
            format!(" ORDER BY rowid DESC LIMIT {RANK_CAP}")
        } else {
            String::new()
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

/// Matching messages whose `bm25` is computed in `best` order (the newest ones). A query with
/// more matches ranks those only and falls back to the full set when they yield too few
/// threads; very common words rank almost the same anyway (low IDF).
const RANK_CAP: i64 = 10_000;

/// Newest messages per word that ladder step 4 looks at.
const ANY_WORD_CAP: i64 = 3000;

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
    // Relevance per thread: per word the best `bm25` among its newest matches, summed over
    // the words (threads without a ranked match score 0, the worst).
    let cap = if all_terms { RANK_CAP } else { ANY_WORD_CAP };
    let arms: Vec<String> = terms
        .iter()
        .enumerate()
        .map(|(k, t)| {
            let w = s.p(t.clone());
            format!(
                "SELECT {k} AS k, f.r AS r, m.gm_thrid AS thr FROM (SELECT rowid AS id, {BM25} AS r FROM messages_fts WHERE messages_fts MATCH {w} ORDER BY rowid DESC LIMIT {cap}) f CROSS JOIN messages m INDEXED BY idx_messages_fts_cover ON m.id = f.id"
            )
        })
        .collect();
    let scored = format!(
        "WITH u AS MATERIALIZED (SELECT k, thr, MIN(r) AS r FROM ({arms}) GROUP BY k, thr),
         sc AS (SELECT thr, COUNT(*) AS n, SUM(r) AS r FROM u GROUP BY thr)",
        arms = arms.join(" UNION ALL ")
    );
    let n = s.p(now);
    let rank = relevance("coalesce(sc.r, 0.0)", &n);
    let set = |w: &str| {
        format!(
            "SELECT DISTINCT m.gm_thrid AS thr FROM messages_fts CROSS JOIN messages m INDEXED BY idx_messages_fts_cover ON m.id = messages_fts.rowid WHERE messages_fts MATCH {w}"
        )
    };
    let sql = if all_terms {
        let ins: Vec<String> = terms
            .iter()
            .map(|t| {
                let w = s.p(t.clone());
                format!(" AND t.gm_thrid IN ({})", set(&w))
            })
            .collect();
        let order = match q.sort {
            Sort::Best => format!("{rank}, t.last_message_at DESC, t.gm_thrid DESC"),
            other => date_order(other).to_string(),
        };
        format!(
            "{scored} SELECT t.gm_thrid FROM threads t LEFT JOIN sc ON sc.thr = t.gm_thrid
             WHERE {tw}{ins}{msg} ORDER BY {order} LIMIT {lim}",
            ins = ins.concat(),
            lim = s.p(limit)
        )
    } else {
        // Any-word: only each word's newest `ANY_WORD_CAP` messages are considered (a word in
        // most of the mailbox would otherwise join every message). More words first.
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
    /// 3 every word as prefix; 4 any word. Empty `hits`: 1.
    pub step: u8,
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

/// Whether `words` match more messages than `best` ranks ([`RANK_CAP`]).
fn over_cap(conn: &Connection, words: &str) -> DbResult<bool> {
    Ok(conn
        .prepare_cached(&format!(
            "SELECT 1 FROM messages_fts WHERE messages_fts MATCH ?1 LIMIT 1 OFFSET {RANK_CAP}"
        ))?
        .exists([words])?)
}

/// Run one step: ids, best messages, excerpts, thread rows.
fn run(
    conn: &Connection,
    base: &Sql,
    q: &Query,
    me: &[String],
    now: i64,
    limit: i64,
    plan: &Plan,
) -> DbResult<Vec<SearchHit>> {
    let ids_of = |(sql, vals): (String, Vec<Value>)| -> DbResult<Vec<i64>> {
        Ok(conn
            .prepare(&sql)?
            .query_map(params_from_iter(vals), |r| r.get(0))?
            .collect::<Result<_, _>>()?)
    };
    let (ids, words, use_msg) = match plan {
        Plan::Query | Plan::Expr(_) => {
            let words = match plan {
                Plan::Expr(e) => e.clone(),
                _ => match_expr(q),
            };
            let cap = q.sort == Sort::Best && !words.is_empty();
            let mut ids = ids_of(phase1(base.fresh(), q, me, now, limit, &words, cap))?;
            // Too few threads among the ranked newest matches: rank them all.
            if cap && (ids.len() as i64) < limit && over_cap(conn, &words)? {
                ids = ids_of(phase1(base.fresh(), q, me, now, limit, &words, false))?;
            }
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
                    return Ok(Vec::new());
                }
            }
            if live.is_empty() {
                return Ok(Vec::new());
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
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let ids_json = json_ids(&ids);
    let best = best_messages(conn, base.fresh(), q, me, now, &ids_json, &words, use_msg)?;
    let mut excerpts = if words.is_empty() {
        HashMap::new()
    } else {
        let rowids: Vec<i64> = best.values().map(|b| b.3).collect();
        excerpts(conn, &words, &rowids)?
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
    run(conn, &base, q, me, now, limit, &Plan::Query)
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
    let miss = Ladder {
        hits: Vec::new(),
        step: 1,
    };
    if q.is_empty() {
        return Ok(miss);
    }
    let base = Sql::new(conn, q, me)?;
    let hits = run(conn, &base, q, me, now, limit, &Plan::Query)?;
    if !hits.is_empty() {
        return Ok(Ladder { hits, step: 1 });
    }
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
        let hits = run(conn, &base, q, me, now, limit, &Plan::Terms(terms, true))?;
        if !hits.is_empty() {
            return Ok(Ladder { hits, step: 2 });
        }
    }
    let mut splits = HashMap::new();
    for (t, _) in &words {
        if let Some(sp) = search_compound::split(conn, t)? {
            splits.insert(t.to_lowercase(), sp);
        }
    }
    if !splits.is_empty() || words.iter().any(|(t, p)| !p && !is_phrase(t)) {
        let mut q3 = q.clone();
        for c in &mut q3.clauses {
            if !c.neg
                && let Cond::Text { text, prefix } = &mut c.cond
                && !is_phrase(text)
            {
                *prefix = true;
            }
        }
        let expr = Plan::Expr(match_expr_split(&q3, &splits));
        let hits = run(conn, &base, &q3, me, now, limit, &expr)?;
        if !hits.is_empty() {
            return Ok(Ladder { hits, step: 3 });
        }
    }
    if words.len() >= 2 {
        let terms = words.iter().map(|(t, _)| term(t, !is_phrase(t))).collect();
        let hits = run(conn, &base, q, me, now, limit, &Plan::Terms(terms, false))?;
        if !hits.is_empty() {
            return Ok(Ladder { hits, step: 4 });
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
        let (sql, vals) = phase1(s, &pq, &me, NOW, 100, &w, false);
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
                let (sql, _) = phase1(Sql::new(c, &pq, &me)?, &pq, &me, NOW, 100, &w, false);
                assert!(!sql.contains("snippet("), "{q}: {sql}");
                assert_eq!(sql.contains("bm25("), rank, "{q}: {sql}");
            }
            Ok(())
        })
        .unwrap();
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
