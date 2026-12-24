//! Delete proposals storage (v16 WP-B): the delete history (`delete_log`, written when a
//! thread reaches Gmail's Trash), "Keep" verdicts, and [`propose`], which turns stored mail
//! plus that history into proposals with the pure rules in `crate::proposals`.

use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::DbResult;
use super::threads::json_vec;
use crate::proposals::{self, KeyKind, KeyStats, Proposal, ThreadFacts, Verdict};
use crate::workflow::{Facts, Headers};

/// History cap: rows older than this go.
pub const KEEP_DAYS: i64 = 365;
/// History cap: at most this many rows.
pub const MAX_ROWS: i64 = 5000;

fn own(me: &[String], addr: &str) -> bool {
    me.iter().any(|m| m.eq_ignore_ascii_case(addr.trim()))
}

/// Addresses I have written to (To / Cc of my messages), lowercase: `contacts.sent > 0`
/// (migration 023, built for `me` through `stats::ensure`).
pub fn wrote_to(conn: &Connection, me: &[String]) -> DbResult<HashSet<String>> {
    let mut out = HashSet::new();
    if me.is_empty() {
        return Ok(out);
    }
    super::stats::ensure(conn, me)?;
    let mut stmt = conn.prepare_cached("SELECT email FROM contacts WHERE sent > 0")?;
    for e in stmt.query_map([], |r| r.get::<_, String>(0))? {
        out.insert(e?);
    }
    Ok(out)
}

/// The pre-v20 reader (scan of my messages), kept to check the new one against.
#[cfg(test)]
fn old_wrote_to(conn: &Connection, me: &[String]) -> DbResult<HashSet<String>> {
    use super::contacts::parse_addr;
    use rusqlite::params_from_iter;
    let mut out = HashSet::new();
    if me.is_empty() {
        return Ok(out);
    }
    let marks = vec!["?"; me.len()].join(",");
    let mut stmt = conn.prepare(&format!(
        "SELECT to_addrs, cc_addrs FROM messages WHERE from_addr COLLATE NOCASE IN ({marks})"
    ))?;
    let rows = stmt.query_map(params_from_iter(me), |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?;
    for row in rows {
        let (to, cc) = row?;
        for a in json_vec(to).into_iter().chain(json_vec(cc)) {
            if let Some((_, e)) = parse_addr(&a) {
                out.insert(e);
            }
        }
    }
    Ok(out)
}

/// Gmail labels that are thread state, not a user label.
const STATE_LABELS: &[&str] = &[
    super::thread_state::MUTED_LABEL,
    super::thread_state::SNOOZED_LABEL,
    super::thread_state::TODO_LABEL,
];

/// Facts of one stored, not trashed thread (`None` = unknown or trashed).
pub fn facts(
    conn: &Connection,
    gm_thrid: i64,
    me: &[String],
    wrote: &HashSet<String>,
) -> DbResult<Option<ThreadFacts>> {
    let t = conn
        .query_row(
            "SELECT container, group_key, needs_action, pinned, snoozed_until, remind_at, dev,
                    unread_count
             FROM threads WHERE gm_thrid = ?1 AND trashed_at IS NULL",
            [gm_thrid],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, bool>(2)?,
                    r.get::<_, bool>(3)?,
                    r.get::<_, Option<i64>>(4)?,
                    r.get::<_, Option<i64>>(5)?,
                    r.get::<_, i64>(6)?,
                    r.get::<_, i64>(7)?,
                ))
            },
        )
        .optional()?;
    let Some((container, group_key, needs, pinned, snoozed, remind, dev, unread)) = t else {
        return Ok(None);
    };
    let mut stmt = conn.prepare_cached(
        "SELECT from_addr, from_name, to_addrs, cc_addrs, subject, headers_json,
                has_attachments, has_ics
         FROM messages WHERE gm_thrid = ?1 ORDER BY received_at DESC, id DESC",
    )?;
    let msgs = stmt
        .query_map([gm_thrid], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, bool>(6)?,
                r.get::<_, bool>(7)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut f = ThreadFacts {
        gm_thrid,
        container,
        group_key,
        read: unread == 0,
        needs_action: needs,
        pinned,
        snoozed: snoozed.is_some(),
        reminder: remind.is_some(),
        dev: dev > 0,
        ..Default::default()
    };
    let labels = super::workflow::thread_labels(conn, gm_thrid)?;
    f.todo = labels.iter().any(|l| l == super::thread_state::TODO_LABEL);
    f.user_label = labels
        .iter()
        .any(|l| !STATE_LABELS.contains(&l.as_str()) && !l.starts_with('\\'));
    let mut newest: Option<(String, String, Vec<String>, String, Headers)> = None;
    for (addr, name, to, cc, subject, headers, att, ics) in msgs {
        f.attachment |= att;
        f.ics |= ics;
        if own(me, &addr) {
            f.any_mine = true;
        } else if newest.is_none() {
            let mut rcpt = json_vec(to);
            rcpt.extend(json_vec(cc));
            newest = Some((
                addr,
                name,
                rcpt,
                subject,
                serde_json::from_str(&headers).unwrap_or_default(),
            ));
        }
    }
    let Some((addr, name, rcpt, subject, headers)) = newest else {
        return Ok(Some(f));
    };
    f.from_addr = addr.trim().to_lowercase();
    f.wrote_to_sender = wrote.contains(&f.from_addr);
    f.list_id = headers.get("list-id").map(|l| list_key(l));
    f.unsub = headers.contains_key("list-unsubscribe");
    f.automated = crate::workflow::is_automated(&Facts {
        from_addr: &f.from_addr,
        subject: &subject,
        body: "",
        headers: &headers,
        bulk_hint: false,
    });
    f.category = super::categories::resolve_many(conn, &[f.from_addr.as_str()])?
        .get(&f.from_addr)
        .map(|c| c.category.id().to_string());
    // Rules that send this mail to Needs answer or flag it.
    if let Some(r) = super::rules::match_sender(conn, &f.from_addr)? {
        f.rule_needs_answer |= r.target_container == super::Container::NeedsAnswer;
    }
    if let Some(k) = f.group_key.as_deref()
        && let Some((_, c)) = super::smart_rules::find_stack_rule(conn, k)?
    {
        f.rule_needs_answer |= c == super::Container::NeedsAnswer;
    }
    let input = crate::workflow::smart::RuleInput {
        from_addr: &f.from_addr,
        from_name: &name,
        to: &rcpt,
        subject: &subject,
        headers: &headers,
        group_key: f.group_key.as_deref(),
        labels: &labels,
        kind: None,
    };
    use crate::workflow::smart::Action;
    f.smart_needs_action = super::smart_rules::load_enabled(conn)?
        .iter()
        .filter(|r| r.matches(&input))
        .flat_map(|r| r.actions.iter())
        .any(|a| {
            matches!(
                a,
                Action::SetNeedsAction { value: true }
                    | Action::Move {
                        container: super::Container::NeedsAnswer
                    }
            )
        });
    Ok(Some(f))
}

/// `List-Id` value -> its `<id>` part (or the trimmed value), lowercase.
pub(crate) fn list_key(v: &str) -> String {
    let v = v.trim();
    let id = match (v.rfind('<'), v.rfind('>')) {
        (Some(l), Some(r)) if l < r => &v[l + 1..r],
        _ => v,
    };
    id.trim().to_lowercase()
}

/// Log a thread that is about to leave for Gmail's Trash (call before `trash::purge`).
/// Threads with no foreign sender are not logged. Consumes a `proposal_trash` mark.
pub fn record(conn: &Connection, gm_thrid: i64, me: &[String], now: i64) -> DbResult<bool> {
    // A mark from an earlier, undone proposal delete does not count.
    let via: bool = conn
        .query_row(
            "SELECT 1 FROM proposal_trash p JOIN threads t ON t.gm_thrid = p.gm_thrid
             WHERE p.gm_thrid = ?1 AND (t.trashed_at IS NULL OR p.at >= t.trashed_at)",
            [gm_thrid],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    conn.execute("DELETE FROM proposal_trash WHERE gm_thrid = ?1", [gm_thrid])?;
    let row = conn
        .query_row(
            "SELECT container, group_key, unread_count, last_message_at FROM threads
             WHERE gm_thrid = ?1",
            [gm_thrid],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            },
        )
        .optional()?;
    let Some((container, group_key, unread, last)) = row else {
        return Ok(false);
    };
    let mut stmt = conn.prepare_cached(
        "SELECT from_addr, headers_json FROM messages WHERE gm_thrid = ?1
         ORDER BY received_at DESC, id DESC",
    )?;
    let msgs = stmt
        .query_map([gm_thrid], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let Some((addr, headers)) = msgs.into_iter().find(|(a, _)| !own(me, a)) else {
        return Ok(false);
    };
    let addr = addr.trim().to_lowercase();
    let headers: Headers = serde_json::from_str(&headers).unwrap_or_default();
    let domain = addr
        .rsplit_once('@')
        .map(|(_, d)| d.to_string())
        .unwrap_or_default();
    let category = super::categories::resolve_many(conn, &[addr.as_str()])?
        .get(&addr)
        .map(|c| c.category.id().to_string());
    conn.execute(
        "INSERT INTO delete_log (at, gm_thrid, from_addr, domain, group_key, list_id, category,
                                 container, opened, age_secs, via_proposal)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            now,
            gm_thrid,
            addr,
            domain,
            group_key,
            headers.get("list-id").map(|l| list_key(l)),
            category,
            container,
            unread == 0,
            (now - last).max(0),
            via
        ],
    )?;
    prune(conn, now)?;
    Ok(true)
}

/// Drop history older than [`KEEP_DAYS`] and beyond [`MAX_ROWS`].
pub fn prune(conn: &Connection, now: i64) -> DbResult<usize> {
    let a = conn.execute(
        "DELETE FROM delete_log WHERE at < ?1",
        [now - KEEP_DAYS * 86_400],
    )?;
    let b = conn.execute(
        "DELETE FROM delete_log WHERE id NOT IN
         (SELECT id FROM delete_log ORDER BY at DESC, id DESC LIMIT ?1)",
        [MAX_ROWS],
    )?;
    Ok(a + b)
}

/// Mark threads trashed from a proposal (read by [`record`] at commit).
pub fn mark_via_proposal(conn: &Connection, gm_thrid: i64, now: i64) -> DbResult<()> {
    conn.execute(
        "INSERT OR REPLACE INTO proposal_trash (gm_thrid, at) VALUES (?1, ?2)",
        params![gm_thrid, now],
    )?;
    Ok(())
}

fn log_value(kind: KeyKind) -> &'static str {
    match kind {
        KeyKind::Stack => "group_key",
        KeyKind::From => "from_addr",
        KeyKind::List => "list_id",
        KeyKind::Domain => "domain",
    }
}

/// Deleted unopened / opened and newest delete per key (keys as `kind:value`).
fn deleted(conn: &Connection, keys: &[String]) -> DbResult<HashMap<String, KeyStats>> {
    let mut out: HashMap<String, KeyStats> = HashMap::new();
    for k in keys {
        let Some((kind, v)) = proposals::key_kind(k).zip(k.split_once(':').map(|x| x.1)) else {
            continue;
        };
        let (du, dopen, last): (i64, i64, Option<i64>) = conn.query_row(
            &format!(
                "SELECT COALESCE(SUM(opened = 0), 0), COALESCE(SUM(opened <> 0), 0), MAX(at)
                 FROM delete_log WHERE {} = ?1",
                log_value(kind)
            ),
            [v],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        if du + dopen > 0 {
            out.insert(
                k.clone(),
                KeyStats {
                    du,
                    dopen,
                    last_delete: last.unwrap_or(0),
                    ..Default::default()
                },
            );
        }
    }
    Ok(out)
}

/// Stored threads (not trashed) of a key: `(unread_count, container, last_message_at)`.
fn kept(conn: &Connection, kind: KeyKind, v: &str) -> DbResult<Vec<(i64, String, i64)>> {
    let sql = match kind {
        KeyKind::Stack => {
            "SELECT unread_count, container, last_message_at FROM threads
             WHERE group_key = ?1 AND trashed_at IS NULL"
        }
        KeyKind::From => {
            "SELECT unread_count, container, last_message_at FROM threads
             WHERE trashed_at IS NULL AND gm_thrid IN
               (SELECT gm_thrid FROM messages WHERE from_addr = ?1 COLLATE NOCASE)"
        }
        KeyKind::List => {
            "SELECT unread_count, container, last_message_at FROM threads
             WHERE trashed_at IS NULL AND gm_thrid IN
               (SELECT gm_thrid FROM messages
                WHERE instr(lower(json_extract(headers_json, '$.\"list-id\"')), ?1) > 0)"
        }
        KeyKind::Domain => {
            "SELECT unread_count, container, last_message_at FROM threads
             WHERE trashed_at IS NULL AND gm_thrid IN
               (SELECT gm_thrid FROM messages
                WHERE lower(substr(from_addr, -length(?1) - 1)) = '@' || lower(?1))"
        }
    };
    let mut stmt = conn.prepare_cached(sql)?;
    let rows = stmt.query_map([v], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Evidence per key: deletes from the log, kept / ignored from stored mail. Only keys with
/// at least 4 unopened deletes get the (costlier) kept count; the others cannot propose.
pub fn stats(conn: &Connection, keys: &[String], now: i64) -> DbResult<HashMap<String, KeyStats>> {
    let mut out = deleted(conn, keys)?;
    for (k, st) in out.iter_mut().filter(|(_, s)| s.du >= 4) {
        let (Some(kind), Some((_, v))) = (proposals::key_kind(k), k.split_once(':')) else {
            continue;
        };
        for (unread, container, last) in kept(conn, kind, v)? {
            if unread == 0 {
                st.kr += 1;
            } else if matches!(container.as_str(), "feed" | "paper-trail")
                && now - last > proposals::IGNORED_AFTER
            {
                st.ig += 1;
            }
        }
    }
    Ok(out)
}

/// All verdicts (`thread:<id>` and key verdicts).
pub fn verdicts(conn: &Connection) -> DbResult<HashMap<String, Verdict>> {
    let mut stmt = conn.prepare_cached("SELECT key, keeps, at FROM proposal_verdict")?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            Verdict {
                keeps: r.get(1)?,
                at: r.get(2)?,
            },
        ))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// "Keep": the thread is never proposed again; `key` (the proposing key) is silenced for
/// 30 days the first time, for good the second. Returns the key's keep count.
pub fn keep(conn: &Connection, gm_thrid: i64, key: Option<&str>, now: i64) -> DbResult<i64> {
    conn.execute(
        "INSERT OR REPLACE INTO proposal_verdict (key, kind, keeps, at) VALUES (?1, 'thread', 1, ?2)",
        params![format!("thread:{gm_thrid}"), now],
    )?;
    let Some(k) = key.filter(|k| proposals::key_kind(k).is_some()) else {
        return Ok(0);
    };
    let kind = proposals::key_kind(k)
        .map(KeyKind::as_str)
        .unwrap_or("from");
    conn.execute(
        "INSERT INTO proposal_verdict (key, kind, keeps, at) VALUES (?1, ?2, 1, ?3)
         ON CONFLICT(key) DO UPDATE SET keeps = keeps + 1, at = excluded.at",
        params![k, kind, now],
    )?;
    Ok(conn.query_row(
        "SELECT keeps FROM proposal_verdict WHERE key = ?1",
        [k],
        |r| r.get(0),
    )?)
}

/// Forget a key: its verdict and its delete history. Returns rows removed.
pub fn forget(conn: &Connection, key: &str) -> DbResult<usize> {
    let mut n = conn.execute("DELETE FROM proposal_verdict WHERE key = ?1", [key])?;
    if let (Some(kind), Some((_, v))) = (proposals::key_kind(key), key.split_once(':')) {
        n += conn.execute(
            &format!("DELETE FROM delete_log WHERE {} = ?1", log_value(kind)),
            [v],
        )?;
    }
    Ok(n)
}

/// A learned key for `/view/proposed`.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Learned {
    pub key: String,
    pub kind: &'static str,
    pub value: String,
    pub du: i64,
    pub dopen: i64,
    pub last: i64,
    /// Keep count of a verdict on it (0 = none).
    pub keeps: i64,
}

/// Keys with at least 3 deletes (sender, stack, list), most deletes first, plus keys with a
/// verdict.
pub fn learned(conn: &Connection) -> DbResult<Vec<Learned>> {
    let verdicts = verdicts(conn)?;
    let mut out = Vec::new();
    for kind in [KeyKind::From, KeyKind::Stack, KeyKind::List] {
        let col = log_value(kind);
        let mut stmt = conn.prepare(&format!(
            "SELECT {col}, SUM(opened = 0), SUM(opened <> 0), MAX(at) FROM delete_log
             WHERE {col} IS NOT NULL GROUP BY {col} HAVING COUNT(*) >= 3"
        ))?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?;
        for row in rows {
            let (value, du, dopen, last) = row?;
            let key = proposals::key(kind, &value);
            out.push(Learned {
                keeps: verdicts.get(&key).map_or(0, |v| v.keeps),
                key,
                kind: kind.label(),
                value,
                du,
                dopen,
                last,
            });
        }
    }
    for (k, v) in &verdicts {
        if let Some(kind) = proposals::key_kind(k)
            && !out.iter().any(|l| &l.key == k)
        {
            out.push(Learned {
                key: k.clone(),
                kind: kind.label(),
                value: k.split_once(':').map_or("", |x| x.1).to_string(),
                du: 0,
                dopen: 0,
                last: v.at,
                keeps: v.keeps,
            });
        }
    }
    out.sort_by(|a, b| {
        (b.du + b.dopen)
            .cmp(&(a.du + a.dopen))
            .then(a.key.cmp(&b.key))
    });
    Ok(out)
}

/// Proposals among `ids` (stored threads), keyed by thread id. Cheap when nothing was
/// ever deleted: no history, no work.
pub fn propose(
    conn: &Connection,
    me: &[String],
    ids: &[i64],
    now: i64,
) -> DbResult<HashMap<i64, Proposal>> {
    let mut out = HashMap::new();
    let any: bool = conn
        .query_row("SELECT 1 FROM delete_log LIMIT 1", [], |_| Ok(()))
        .optional()?
        .is_some();
    if !any || ids.is_empty() {
        return Ok(out);
    }
    let wrote = wrote_to(conn, me)?;
    let mut all = Vec::new();
    for &id in ids {
        if let Some(f) = facts(conn, id, me, &wrote)?
            && proposals::excluded(&f).is_none()
        {
            all.push(f);
        }
    }
    let mut keys: Vec<String> = all
        .iter()
        .flat_map(|f| proposals::keys(f).into_iter().map(|(_, k)| k))
        .collect();
    keys.sort();
    keys.dedup();
    let st = stats(conn, &keys, now)?;
    let verdicts = verdicts(conn)?;
    for f in &all {
        if let Some(p) = proposals::score(f, &st, &verdicts, now) {
            out.insert(f.gm_thrid, p);
        }
    }
    Ok(out)
}

/// Proposals in the given containers (all stored threads there), newest first.
pub fn propose_in(
    conn: &Connection,
    me: &[String],
    containers: &[&str],
    now: i64,
) -> DbResult<Vec<Proposal>> {
    let mut ids = Vec::new();
    for c in containers {
        let mut stmt = conn.prepare_cached(
            "SELECT gm_thrid FROM threads WHERE container = ?1 AND trashed_at IS NULL
             AND unread_count > 0 ORDER BY last_message_at DESC",
        )?;
        let rows = stmt.query_map([c], |r| r.get::<_, i64>(0))?;
        for r in rows {
            ids.push(r?);
        }
    }
    let mut by = propose(conn, me, &ids, now)?;
    Ok(ids.into_iter().filter_map(|id| by.remove(&id)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use crate::db::threads::{NewMessage, upsert_message};

    const NOW: i64 = 1_800_000_000;

    fn me() -> Vec<String> {
        vec!["me@gmail.com".into()]
    }

    fn add(
        c: &mut Connection,
        id: i64,
        from: &str,
        read: bool,
        container: super::super::Container,
    ) {
        let m = NewMessage {
            gm_msgid: id,
            gm_thrid: id,
            imap_uid: id as u32,
            message_id_header: format!("<m{id}@x>"),
            from_addr: from.into(),
            subject: format!("deal {id}"),
            body_text: "x".into(),
            is_read: read,
            labels: vec!["\\Inbox".into()],
            received_at: NOW - 86_400,
            headers: [("list-unsubscribe".to_string(), "<mailto:u@x>".to_string())]
                .into_iter()
                .collect(),
            ..Default::default()
        };
        upsert_message(c, &m, container).unwrap();
    }

    #[test]
    fn record_logs_and_proposes_after_five_unopened() {
        use super::super::Container::Feed;
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            for id in 1..=6 {
                add(c, id, "deals@shop.example", false, Feed);
            }
            assert!(propose(c, &me(), &[6], NOW)?.is_empty());
            for id in 1..=5 {
                assert!(record(c, id, &me(), NOW)?);
                c.execute("DELETE FROM threads WHERE gm_thrid = ?1", [id])?;
            }
            let p = propose(c, &me(), &[6], NOW)?;
            let p = &p[&6];
            assert_eq!(p.key, "from:deals@shop.example");
            assert_eq!((p.du, p.total), (5, 5));
            // Keep: never this thread; the key is off for 30 days.
            assert_eq!(keep(c, 6, Some(&p.key), NOW)?, 1);
            assert!(propose(c, &me(), &[6], NOW)?.is_empty());
            add(c, 7, "deals@shop.example", false, Feed);
            assert!(propose(c, &me(), &[7], NOW)?.is_empty());
            assert!(!propose(c, &me(), &[7], NOW + proposals::KEEP_OFF + 1)?.is_empty());
            // Forget drops verdict and history.
            assert!(forget(c, "from:deals@shop.example")? >= 6);
            assert!(propose(c, &me(), &[7], NOW)?.is_empty());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn own_mail_is_not_logged_and_prune_caps() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            add(c, 1, "me@gmail.com", true, super::super::Container::Done);
            assert!(!record(c, 1, &me(), NOW)?);
            add(c, 2, "a@x.example", true, super::super::Container::Done);
            mark_via_proposal(c, 2, NOW)?;
            assert!(record(c, 2, &me(), NOW - (KEEP_DAYS + 1) * 86_400)?);
            let via: i64 = c.query_row("SELECT via_proposal FROM delete_log", [], |r| r.get(0))?;
            assert_eq!(via, 1);
            assert_eq!(prune(c, NOW)?, 1);
            Ok(())
        })
        .unwrap();
    }

    /// Keelstack SEC-SQL-008: `_` / `%` in a domain key are literal, not LIKE wildcards.
    #[test]
    fn domain_key_matches_literally() {
        use super::super::Container::Feed;
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            add(c, 1, "a@shop_x.example", false, Feed);
            add(c, 2, "b@shopyx.example", false, Feed);
            add(c, 3, "c@Shop_X.Example", false, Feed);
            assert_eq!(kept(c, KeyKind::Domain, "shop_x.example")?.len(), 2);
            assert!(kept(c, KeyKind::Domain, "%")?.is_empty());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn list_key_takes_the_angle_part() {
        assert_eq!(list_key("Deals <Deals.Shop.Example>"), "deals.shop.example");
        assert_eq!(list_key("plain"), "plain");
    }
    /// Varied mail for the reader checks: case variants, "Name <a@b>" recipients, Cc, junk
    /// entries, mail to myself, received mail and a trashed thread.
    fn seed_rcpt(c: &mut Connection) {
        let rows: [(i64, &str, &[&str], &[&str]); 6] = [
            (
                101,
                "Me@Gmail.com",
                &["\"Ann A.\" <ANN@x.com>", "bad entry"],
                &["bob@y.com"],
            ),
            (
                102,
                "me@gmail.com",
                &["Carl <carl@z.com>", "me@gmail.com"],
                &[],
            ),
            (
                103,
                "ann@x.com",
                &["me@gmail.com", "Dora <dora@w.com>"],
                &[],
            ),
            (104, "me@gmail.com", &["Eve <EVE@v.com>"], &["x <y>"]),
            (105, "other@me2.example", &["fred@u.com"], &[]),
            (106, "bob@y.com", &["me@gmail.com"], &["gina@t.com"]),
        ];
        for (id, from, to, cc) in rows {
            let m = NewMessage {
                gm_msgid: id,
                gm_thrid: id,
                imap_uid: id as u32,
                message_id_header: format!("<m{id}@x>"),
                from_addr: from.into(),
                to_addrs: to.iter().map(|s| s.to_string()).collect(),
                cc_addrs: cc.iter().map(|s| s.to_string()).collect(),
                subject: "s".into(),
                body_text: "x".into(),
                received_at: NOW - id,
                ..Default::default()
            };
            upsert_message(c, &m, super::super::Container::Feed).unwrap();
        }
        assert!(super::super::trash::trash(c, 104).unwrap());
    }

    #[test]
    fn wrote_to_matches_old() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            seed_rcpt(c);
            let new = wrote_to(c, &me())?;
            assert_eq!(new, old_wrote_to(c, &me())?);
            let mut v: Vec<_> = new.into_iter().collect();
            v.sort();
            assert_eq!(
                v,
                [
                    "ann@x.com",
                    "bob@y.com",
                    "carl@z.com",
                    "eve@v.com",
                    "me@gmail.com"
                ]
            );
            assert!(wrote_to(c, &[])?.is_empty());
            let both = vec!["me@gmail.com".to_string(), "OTHER@me2.example".to_string()];
            assert_eq!(wrote_to(c, &both)?, old_wrote_to(c, &both)?);
            Ok(())
        })
        .unwrap();
    }
}
