//! Notice kinds on threads (zero plan F3): `threads.notice_kind` (migration 043) set at ingest
//! from the latest message ([`record`]), filled for older mail by [`backfill`] (marker
//! `app_kv` `notice_v1`), and the smart-rule action `keep_newest` ([`keep_newest`]).

use rusqlite::{Connection, OptionalExtension, params};

use super::workflow::GmailOp;
use super::{Container, DbResult, threads};
use crate::workflow::notice::{self, Kind};
use crate::workflow::{Facts, Headers};

/// `app_kv` key set once the backfill is done.
pub const MARKER: &str = "notice_v1";
/// `app_kv` key: last `gm_thrid` the backfill handled.
const CURSOR: &str = "notice_v1_at";

/// Store `kind` for a thread when the message received at `received_at` is its newest.
pub fn record(
    conn: &Connection,
    gm_thrid: i64,
    received_at: i64,
    kind: Option<Kind>,
) -> DbResult<()> {
    conn.execute(
        "UPDATE threads SET notice_kind = ?2 WHERE gm_thrid = ?1 AND NOT EXISTS
           (SELECT 1 FROM messages WHERE gm_thrid = ?1 AND received_at > ?3)",
        params![gm_thrid, kind.map(Kind::as_str), received_at],
    )?;
    Ok(())
}

fn kv(conn: &Connection, key: &str) -> DbResult<Option<String>> {
    Ok(conn
        .query_row("SELECT value FROM app_kv WHERE key = ?1", [key], |r| {
            r.get(0)
        })
        .optional()?)
}

fn set_kv(conn: &Connection, key: &str, value: &str) -> DbResult<()> {
    conn.execute(
        "INSERT OR REPLACE INTO app_kv (key, value) VALUES (?1, ?2)",
        params![key, value],
    )?;
    Ok(())
}

/// Kind of a thread's newest message not sent from one of `me` (`None` when there is none).
fn thread_kind(conn: &Connection, gm_thrid: i64, me: &[String]) -> DbResult<Option<Kind>> {
    let mut st = conn.prepare_cached(
        "SELECT m.from_addr, m.subject, m.headers_json, t.container = 'feed'
         FROM messages m JOIN threads t ON t.gm_thrid = m.gm_thrid
         WHERE m.gm_thrid = ?1 ORDER BY m.received_at DESC, m.id DESC",
    )?;
    let mut rows = st.query([gm_thrid])?;
    while let Some(r) = rows.next()? {
        let from: String = r.get(0)?;
        if me.iter().any(|a| a.eq_ignore_ascii_case(from.trim())) {
            continue;
        }
        let subject: String = r.get(1)?;
        let headers: Headers = serde_json::from_str(&r.get::<_, String>(2)?).unwrap_or_default();
        let feed: bool = r.get(3)?;
        return Ok(notice::kind(&Facts {
            from_addr: &from,
            subject: &subject,
            body: "",
            headers: &headers,
            bulk_hint: headers.is_empty() && feed,
        }));
    }
    Ok(None)
}

/// Classify up to `batch` threads stored before migration 043 (resumable); `true` once done
/// (then the marker is set and later calls return at once). `me`: own addresses.
pub fn backfill(conn: &Connection, me: &[String], batch: i64) -> DbResult<bool> {
    if kv(conn, MARKER)?.is_some() {
        return Ok(true);
    }
    let at: i64 = kv(conn, CURSOR)?
        .and_then(|v| v.parse().ok())
        .unwrap_or(i64::MIN);
    let ids: Vec<i64> = conn
        .prepare("SELECT gm_thrid FROM threads WHERE gm_thrid > ?1 ORDER BY gm_thrid LIMIT ?2")?
        .query_map(params![at, batch], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let tx = conn.unchecked_transaction()?;
    for id in &ids {
        let k = thread_kind(&tx, *id, me)?;
        tx.execute(
            "UPDATE threads SET notice_kind = ?2 WHERE gm_thrid = ?1",
            params![id, k.map(Kind::as_str)],
        )?;
    }
    let done = (ids.len() as i64) < batch;
    match ids.last() {
        Some(last) if !done => set_kv(&tx, CURSOR, &last.to_string())?,
        _ => set_kv(&tx, MARKER, "1")?,
    }
    tx.commit()?;
    Ok(done)
}

/// `keep_newest` for `gm_thrid`: older live threads of its stack outside Done move to Done.
/// A `ci` thread acts only when its newest message is an ok run, and then only on older `ci`
/// threads. Each move is logged in `triage_log` (via `rule`). Returns the Gmail ops that
/// mirror the moves.
pub fn keep_newest(conn: &Connection, gm_thrid: i64) -> DbResult<Vec<GmailOp>> {
    let row: Option<(Option<String>, Option<String>, i64)> = conn
        .query_row(
            "SELECT group_key, notice_kind, last_message_at FROM threads WHERE gm_thrid = ?1",
            [gm_thrid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((Some(key), kind, at)) = row else {
        return Ok(Vec::new());
    };
    let ci = kind.as_deref() == Some(Kind::Ci.as_str());
    if ci {
        let subject: String = conn.query_row(
            "SELECT subject FROM messages WHERE gm_thrid = ?1
             ORDER BY received_at DESC, id DESC LIMIT 1",
            [gm_thrid],
            |r| r.get(0),
        )?;
        if notice::ci_ok(&subject) != Some(true) {
            return Ok(Vec::new());
        }
    }
    let older: Vec<(i64, String)> = conn
        .prepare(
            "SELECT gm_thrid, container FROM threads
             WHERE group_key = ?1 AND gm_thrid <> ?2 AND trashed_at IS NULL
               AND container <> 'done' AND last_message_at < ?3
               AND (?4 = 0 OR notice_kind = 'ci')",
        )?
        .query_map(params![key, gm_thrid, at, ci], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut ops = Vec::new();
    let me = super::stats::stored_me(conn)?.unwrap_or_default();
    let now = super::now_unix();
    for (id, prev) in older {
        let prev: Container = prev.parse().unwrap_or(Container::Screener);
        // Logged before the move, as automation (`rule`: never learned from).
        super::triage_log::record_move(conn, id, Container::Done, "rule", &me, now)?;
        threads::set_container(conn, id, Container::Done)?;
        let (add, remove) = crate::imap::sync::thread_move_delta(Some(prev), Container::Done);
        ops.push(GmailOp::Labels {
            gm_thrid: Some(id),
            uids: threads::thread_uids(conn, id)?,
            add,
            remove,
        });
    }
    Ok(ops)
}
