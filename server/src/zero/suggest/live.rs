//! Suggestions from stored history: the list (`GET /suggestions`) and the one an action just
//! earned (`after_action`, shown in the action's toast).

use std::collections::HashSet;

use rusqlite::{Connection, OptionalExtension};

use super::{Suggestion, Suggestions, score};
use crate::db::DbResult;
use crate::db::triage_log;

/// At most this many toast suggestions per UTC day.
pub const TOASTS_PER_DAY: i64 = 3;
const MAX_LIST: usize = 20;
const TOAST_KEY: &str = "suggest_toast";
/// A log row this young counts as the action just taken.
const FRESH_SECS: i64 = 60;

/// Most specific first (`stack`, `from`, `list`, `domain`).
fn rank(key: &str) -> usize {
    match key.split_once(':').map(|(k, _)| k) {
        Some("stack") => 0,
        Some("from") => 1,
        Some("list") => 2,
        _ => 3,
    }
}

/// Every key over a bar, not silenced, best first (most evidence), at most 20. A key whose
/// threads are all covered by a more specific suggestion, or by a key that has a rule or was
/// dismissed (`domain:` after `from:` was accepted), is left out.
pub fn list(conn: &Connection, now: i64, me: &[String]) -> DbResult<Suggestions> {
    let mut cands: Vec<(Suggestion, HashSet<i64>)> = Vec::new();
    let mut settled: HashSet<i64> = HashSet::new();
    for (st, threads) in triage_log::collect(conn, now, me, None, &[])? {
        if st.has_rule || triage_log::silenced(conn, &st.key, now)? {
            settled.extend(threads);
        } else if let Some(s) = score(&st, now) {
            cands.push((s, threads));
        }
    }
    cands.retain(|(_, t)| !t.is_subset(&settled));
    cands.sort_by(|a, b| {
        rank(&a.0.key)
            .cmp(&rank(&b.0.key))
            .then(b.0.evidence.n.cmp(&a.0.evidence.n))
            .then(a.0.key.cmp(&b.0.key))
    });
    let mut kept: Vec<(Suggestion, HashSet<i64>)> = Vec::new();
    for (s, t) in cands {
        if !kept.iter().any(|(_, k)| t.is_subset(k)) {
            kept.push((s, t));
        }
    }
    let mut items: Vec<Suggestion> = kept.into_iter().map(|(s, _)| s).collect();
    items.sort_by(|a, b| {
        b.evidence
            .n
            .cmp(&a.evidence.n)
            .then(rank(&a.key).cmp(&rank(&b.key)))
            .then(a.key.cmp(&b.key))
    });
    items.truncate(MAX_LIST);
    Ok(Suggestions { items })
}

/// The suggestion the newest logged action on `gm_thrid` earned: a key of that row that is
/// over a bar now and was not without the row, not silenced, within [`TOASTS_PER_DAY`]
/// (counted in `app_kv`). Most specific key wins.
pub fn after_action(
    conn: &Connection,
    gm_thrid: i64,
    now: i64,
    me: &[String],
) -> DbResult<Option<Suggestion>> {
    after_actions(conn, &[gm_thrid], now, me)
}

/// [`after_action`] for one act over several threads (stack / whole-view bulk): the newest
/// fresh row of each thread counts as the act, and a key must be over a bar with all of them
/// and not without them.
pub fn after_actions(
    conn: &Connection,
    gm_thrids: &[i64],
    now: i64,
    me: &[String],
) -> DbResult<Option<Suggestion>> {
    let mut rows: Vec<i64> = Vec::new();
    let mut row_keys_of: Vec<Vec<String>> = Vec::new();
    let mut keys: Vec<String> = Vec::new();
    let mut st = conn.prepare_cached(
        "SELECT id, via, at FROM triage_log WHERE gm_thrid = ?1
         ORDER BY at DESC, id DESC LIMIT 1",
    )?;
    for &t in gm_thrids {
        let row: Option<(i64, String, i64)> = st
            .query_row([t], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?;
        let Some((id, via, at)) = row else { continue };
        // Only the action just taken (an old row is not "this action").
        if now - at > FRESH_SECS || triage_log::AUTOMATED_VIA.contains(&via.as_str()) {
            continue;
        }
        rows.push(id);
        let ks = row_keys(conn, id)?;
        for k in &ks {
            if !keys.contains(k) {
                keys.push(k.clone());
            }
        }
        row_keys_of.push(ks);
    }
    if rows.is_empty() {
        return Ok(None);
    }
    let day = now.div_euclid(86_400);
    let used = toasts_on(conn, day)?;
    if used >= TOASTS_PER_DAY {
        return Ok(None);
    }
    let with = triage_log::collect(conn, now, me, Some(&keys), &[])?;
    // A key of a row already has a rule or was dismissed: the owner has answered that row, so
    // none of its keys is suggested.
    let mut answered: HashSet<&str> = HashSet::new();
    for (st, _) in &with {
        if st.has_rule || triage_log::silenced(conn, &st.key, now)? {
            answered.insert(st.key.as_str());
        }
    }
    let open: HashSet<&String> = row_keys_of
        .iter()
        .filter(|ks| !ks.iter().any(|k| answered.contains(k.as_str())))
        .flatten()
        .collect();
    let without = triage_log::collect(conn, now, me, Some(&keys), &rows)?;
    let mut hits: Vec<Suggestion> = Vec::new();
    for (st, _) in &with {
        if !open.contains(&st.key) {
            continue;
        }
        let Some(s) = score(st, now) else { continue };
        let before = without
            .iter()
            .find(|(b, _)| b.key == st.key)
            .and_then(|(b, _)| score(b, now));
        if before.is_none() && !triage_log::silenced(conn, &s.key, now)? {
            hits.push(s);
        }
    }
    hits.sort_by_key(|s| rank(&s.key));
    let Some(best) = hits.into_iter().next() else {
        return Ok(None);
    };
    conn.execute(
        "INSERT INTO app_kv (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [TOAST_KEY, &format!("{day}:{}", used + 1)],
    )?;
    Ok(Some(best))
}

fn toasts_on(conn: &Connection, day: i64) -> DbResult<i64> {
    let v: Option<String> = conn
        .query_row(
            "SELECT value FROM app_kv WHERE key = ?1",
            [TOAST_KEY],
            |r| r.get(0),
        )
        .optional()?;
    Ok(v.and_then(|v| {
        let (d, n) = v.split_once(':')?;
        (d.parse::<i64>().ok()? == day).then(|| n.parse().ok())?
    })
    .unwrap_or(0))
}

/// Keys of one log row (same rules as the stats).
fn row_keys(conn: &Connection, id: i64) -> DbResult<Vec<String>> {
    let (from, domain, group, list): (String, String, Option<String>, Option<String>) = conn
        .query_row(
            "SELECT from_addr, domain, group_key, list_id FROM triage_log WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
    Ok(triage_log::keys_of(
        &from,
        &domain,
        group.as_deref(),
        list.as_deref(),
    ))
}
