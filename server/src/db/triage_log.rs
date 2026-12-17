//! Triage history for rule suggestions (zero plan F2, migration 043): one `triage_log` row per
//! Done / Delete / Move / To do done, written in the same transaction as the action, plus the
//! Dismiss verdicts (`suggestion_verdict`). Per-key stats live in [`stats`]; the pure scoring in
//! `crate::zero::suggest`.
//!
//! Callers log BEFORE they change the thread ([`record_move`], [`record_effects`],
//! [`trash`]), so `container` / `opened` are the state the owner acted on. Moving a thread back
//! within [`UNDO_WINDOW`] to where a row found it drops that row (an undo is not a decision);
//! `trash::untrash` drops the delete row the same way ([`forget_delete`]).

use std::collections::HashSet;
use std::sync::atomic::{AtomicI64, Ordering};

use rusqlite::{Connection, OptionalExtension, params};

use super::{Container, DbResult};
use crate::workflow::smart::Effects;
use crate::workflow::{Facts, Headers};

mod stats;
#[cfg(test)]
mod tests;

pub use stats::{WINDOW_DAYS, collect, keys_of, stats};
pub(crate) use stats::{has_rule, pretty_domain};

/// History cap: rows older than this go.
pub const KEEP_DAYS: i64 = 365;
/// History cap: at most this many rows.
pub const MAX_ROWS: i64 = 20_000;
/// A move back within this many seconds undoes the logged row instead of adding one.
pub const UNDO_WINDOW: i64 = 600;
/// First Dismiss silences a key this long; the second for good.
pub const DISMISS_SECS: i64 = 30 * 86_400;
/// `via` values that are automation (not learned from).
pub const AUTOMATED_VIA: &[&str] = &["rule", "expire"];

fn own(me: &[String], addr: &str) -> bool {
    me.iter().any(|m| m.eq_ignore_ascii_case(addr.trim()))
}

/// Log one action on a thread (call before changing it). `false` = unknown thread or no
/// foreign sender (own mail is never learned from).
pub fn record(
    conn: &Connection,
    gm_thrid: i64,
    action: &str,
    via: &str,
    me: &[String],
    now: i64,
) -> DbResult<bool> {
    let row = conn
        .query_row(
            "SELECT container, group_key, unread_count, last_message_at, notice_kind
             FROM threads WHERE gm_thrid = ?1",
            [gm_thrid],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, Option<String>>(4)?,
                ))
            },
        )
        .optional()?;
    let Some((container, group_key, unread, last, kind)) = row else {
        return Ok(false);
    };
    let mut stmt = conn.prepare_cached(
        "SELECT from_addr, subject, headers_json FROM messages WHERE gm_thrid = ?1
         ORDER BY received_at DESC, id DESC",
    )?;
    let newest = stmt
        .query_map([gm_thrid], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .find(|(a, _, _)| !a.trim().is_empty() && !own(me, a));
    let Some((addr, subject, headers)) = newest else {
        return Ok(false);
    };
    let addr = addr.trim().to_lowercase();
    let headers: Headers = serde_json::from_str(&headers).unwrap_or_default();
    let facts = Facts {
        from_addr: &addr,
        subject: &subject,
        body: "",
        headers: &headers,
        bulk_hint: false,
    };
    let human = kind.is_none() && !crate::workflow::is_automated(&facts) && !facts.is_bulk();
    let domain = addr
        .rsplit_once('@')
        .map(|(_, d)| d.to_string())
        .unwrap_or_default();
    conn.execute(
        "INSERT INTO triage_log (at, gm_thrid, from_addr, domain, group_key, list_id, kind,
                                 action, container, opened, age_secs, via, human)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        params![
            now,
            gm_thrid,
            addr,
            domain,
            group_key.filter(|g| !g.is_empty()),
            headers
                .get("list-id")
                .map(|l| super::delete_log::list_key(l)),
            kind,
            action,
            container,
            unread == 0,
            (now - last).max(0),
            via,
            human
        ],
    )?;
    Ok(true)
}

/// Log a move of `gm_thrid` to `target` (call before the move). Done on a to-do = `todo_done`;
/// a move to the current container logs nothing; a move back to where a recent row found the
/// thread drops that row (undo).
pub fn record_move(
    conn: &Connection,
    gm_thrid: i64,
    target: Container,
    via: &str,
    me: &[String],
    now: i64,
) -> DbResult<()> {
    let cur: Option<String> = conn
        .query_row(
            "SELECT container FROM threads WHERE gm_thrid = ?1",
            [gm_thrid],
            |r| r.get(0),
        )
        .optional()?;
    let Some(cur) = cur else { return Ok(()) };
    let todo = super::thread_state::get(conn, gm_thrid)?.is_some_and(|s| s.todo);
    if target == Container::Done && todo {
        record(conn, gm_thrid, "todo_done", via, me, now)?;
        return Ok(());
    }
    if cur == target.as_str() {
        return Ok(());
    }
    let last: Option<(i64, String, String, i64)> = conn
        .query_row(
            "SELECT id, container, action, at FROM triage_log WHERE gm_thrid = ?1
             ORDER BY at DESC, id DESC LIMIT 1",
            [gm_thrid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    if let Some((id, was, action, at)) = last
        && was == target.as_str()
        && action != "delete"
        && now - at <= UNDO_WINDOW
    {
        conn.execute("DELETE FROM triage_log WHERE id = ?1", [id])?;
        return Ok(());
    }
    let action = match target {
        Container::Done => "done".to_string(),
        c => format!("move:{}", c.as_str()),
    };
    record(conn, gm_thrid, &action, via, me, now)?;
    Ok(())
}

/// Log what rule / bulk `Effects` will do to a thread (call before `apply_effects`).
pub fn record_effects(
    conn: &Connection,
    gm_thrid: i64,
    e: &Effects,
    via: &str,
    me: &[String],
    now: i64,
) -> DbResult<()> {
    if e.delete {
        if live(conn, gm_thrid)? {
            record(conn, gm_thrid, "delete", via, me, now)?;
        }
        return Ok(());
    }
    let target = if e.delete_after.is_some() {
        Some(Container::Done)
    } else {
        e.container
    };
    match target {
        Some(t) => record_move(conn, gm_thrid, t, via, me, now),
        None => Ok(()),
    }
}

/// Stored and not trashed.
fn live(conn: &Connection, gm_thrid: i64) -> DbResult<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM threads WHERE gm_thrid = ?1 AND trashed_at IS NULL",
            [gm_thrid],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// `trash::trash` with a `delete` row first (only when the thread was not trashed yet).
pub fn trash(conn: &Connection, gm_thrid: i64, via: &str, me: &[String]) -> DbResult<bool> {
    if live(conn, gm_thrid)? {
        record(conn, gm_thrid, "delete", via, me, super::now_unix())?;
    }
    super::trash::trash(conn, gm_thrid)
}

/// Undo of a delete: drop the delete rows written when the thread was trashed (`since`; the
/// row is logged just before, so a minute of slack).
pub fn forget_delete(conn: &Connection, gm_thrid: i64, since: i64) -> DbResult<usize> {
    Ok(conn.execute(
        "DELETE FROM triage_log WHERE gm_thrid = ?1 AND action = 'delete' AND at >= ?2 - 60",
        params![gm_thrid, since],
    )?)
}

/// Threads a Sweep act moved within the last day (`via = 'sweep'`, `move:*`): Sweep leaves
/// them out, so a notice batch moved to Feed does not come back as a feed batch.
pub fn swept(conn: &Connection, now: i64) -> DbResult<HashSet<i64>> {
    let mut st = conn.prepare_cached(
        "SELECT DISTINCT gm_thrid FROM triage_log
         WHERE via = 'sweep' AND action LIKE 'move:%' AND at >= ?1",
    )?;
    let ids = st
        .query_map([now - 86_400], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}

/// Drop rows older than [`KEEP_DAYS`] and beyond [`MAX_ROWS`].
pub fn prune(conn: &Connection, now: i64) -> DbResult<usize> {
    let a = conn.execute(
        "DELETE FROM triage_log WHERE at < ?1",
        [now - KEEP_DAYS * 86_400],
    )?;
    let b = conn.execute(
        "DELETE FROM triage_log WHERE id NOT IN
         (SELECT id FROM triage_log ORDER BY at DESC, id DESC LIMIT ?1)",
        [MAX_ROWS],
    )?;
    Ok(a + b)
}

static LAST_PRUNE: AtomicI64 = AtomicI64::new(0);

/// [`prune`] at most once an hour (called from the timer tick next to `rule_runs`).
pub fn prune_if_due(conn: &Connection, now: i64) -> DbResult<usize> {
    if now - LAST_PRUNE.load(Ordering::Relaxed) < 3600 {
        return Ok(0);
    }
    LAST_PRUNE.store(now, Ordering::Relaxed);
    prune(conn, now)
}

/// Dismiss a suggestion key: silenced for [`DISMISS_SECS`], the second time for good
/// (`i64::MAX`). Returns the new `until`.
pub fn dismiss(conn: &Connection, key: &str, now: i64) -> DbResult<i64> {
    let n: i64 = conn
        .query_row(
            "SELECT dismissals FROM suggestion_verdict WHERE key = ?1",
            [key],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(0)
        + 1;
    let until = if n >= 2 { i64::MAX } else { now + DISMISS_SECS };
    conn.execute(
        "INSERT INTO suggestion_verdict (key, dismissals, until) VALUES (?1, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET dismissals = excluded.dismissals, until = excluded.until",
        params![key, n, until],
    )?;
    Ok(until)
}

/// True while a Dismiss silences `key`.
pub fn silenced(conn: &Connection, key: &str, now: i64) -> DbResult<bool> {
    Ok(conn
        .query_row(
            "SELECT until FROM suggestion_verdict WHERE key = ?1",
            [key],
            |r| r.get::<_, i64>(0),
        )
        .optional()?
        .is_some_and(|until| until > now))
}
