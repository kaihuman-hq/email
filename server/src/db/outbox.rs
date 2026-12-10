//! Outbox queue (Undo Send + retries). Status lifecycle (docs/phase1-plan.md):
//!
//! `queued` → (claim) `sending` → `sent_unarchived`            provider ok (recorded before APPEND)
//!                                 → `sent`                     APPEND ok
//!                                 (stays on APPEND failure; retry APPEND only, backoff,
//!                                  "not filed" after [`MAX_APPEND_TRIES`])
//!                               → `queued` (backoff) / `failed` provider error, `failed` after [`MAX_ATTEMPTS`]
//! Undo = delete while `queued` and `send_at > now`.

use std::fmt;
use std::str::FromStr;

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use super::{DbResult, outbox_attachments};

/// Provider attempts before a row becomes `failed`.
pub const MAX_ATTEMPTS: i64 = 5;
/// Undo Send window.
pub const UNDO_DELAY_SECS: i64 = 10;
/// Sent-Mail APPEND attempts before a `sent_unarchived` row is shown as "not filed".
pub const MAX_APPEND_TRIES: i64 = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutboxStatus {
    Queued,
    Sending,
    Sent,
    SentUnarchived,
    Failed,
}

impl OutboxStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            OutboxStatus::Queued => "queued",
            OutboxStatus::Sending => "sending",
            OutboxStatus::Sent => "sent",
            OutboxStatus::SentUnarchived => "sent_unarchived",
            OutboxStatus::Failed => "failed",
        }
    }
}

impl fmt::Display for OutboxStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for OutboxStatus {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        [
            OutboxStatus::Queued,
            OutboxStatus::Sending,
            OutboxStatus::Sent,
            OutboxStatus::SentUnarchived,
            OutboxStatus::Failed,
        ]
        .into_iter()
        .find(|v| v.as_str() == s)
        .ok_or_else(|| format!("unknown outbox status `{s}`"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OutboxRow {
    pub id: String,
    pub from_identity: String,
    /// Serialized `sender::OutgoingEmail`.
    pub payload_json: String,
    pub send_at: i64,
    pub status: OutboxStatus,
    pub attempts: i64,
    pub last_error: Option<String>,
}

impl OutboxRow {
    fn from_row(r: &Row<'_>) -> rusqlite::Result<Self> {
        let status: String = r.get("status")?;
        Ok(Self {
            id: r.get("id")?,
            from_identity: r.get("from_identity")?,
            payload_json: r.get("payload_json")?,
            send_at: r.get("send_at")?,
            status: status.parse().unwrap_or(OutboxStatus::Failed),
            attempts: r.get("attempts")?,
            last_error: r.get("last_error")?,
        })
    }
}

/// Retry delay after `attempts` failed provider attempts: 30s, 60s, 120s… capped at 1h.
pub fn backoff_secs(attempts: i64) -> i64 {
    let exp = attempts.clamp(1, 8) - 1;
    (30_i64 << exp).min(3600)
}

/// Delay after `tries` failed Sent-Mail APPENDs: 30 s * 2^(tries-1), capped at 1 h.
pub fn append_backoff_secs(tries: i64) -> i64 {
    let exp = tries.clamp(1, 8) - 1;
    (30_i64 << exp).min(3600)
}

/// Queue a message; returns the new outbox id (UUID v4).
pub fn enqueue(
    conn: &Connection,
    from_identity: &str,
    payload_json: &str,
    send_at: i64,
) -> DbResult<String> {
    let id = uuid::Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO outbox (id, from_identity, payload_json, send_at, status)
         VALUES (?1, ?2, ?3, ?4, 'queued')",
        params![id, from_identity, payload_json, send_at],
    )?;
    Ok(id)
}

/// Put row `id` into batch `batch` ("Send separately": one undo cancels the whole batch).
pub fn set_batch(conn: &Connection, id: &str, batch: &str) -> DbResult<()> {
    conn.execute(
        "UPDATE outbox SET batch_id = ?2 WHERE id = ?1",
        params![id, batch],
    )?;
    Ok(())
}

/// Undo of a "Send separately" batch: all its rows go, or none (any row already claimed,
/// due or retried). Copies of files (`fwd = 1`) are dropped, the uploads become pending once.
/// `false` when `batch` names no rows or one is too late.
pub fn cancel_batch(conn: &Connection, batch: &str, now: i64) -> DbResult<bool> {
    let (total, open): (i64, i64) = conn.query_row(
        "SELECT count(*), coalesce(sum(status = 'queued' AND attempts = 0 AND send_at > ?2), 0)
         FROM outbox WHERE batch_id = ?1",
        params![batch, now],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if total == 0 || open != total {
        return Ok(false);
    }
    let ids: Vec<String> = {
        let mut st = conn.prepare("SELECT id FROM outbox WHERE batch_id = ?1")?;
        st.query_map([batch], |r| r.get(0))?
            .collect::<Result<_, _>>()?
    };
    conn.execute("DELETE FROM outbox WHERE batch_id = ?1", [batch])?;
    for id in &ids {
        outbox_attachments::release(conn, id)?;
        super::projects::drop_pending_for_outbox(conn, id)?;
    }
    Ok(true)
}

/// Undo Send: delete if still `queued` and not yet due. Returns `true` if cancelled.
/// Attached files go back to pending uploads so a restored compose can send them again.
pub fn cancel(conn: &Connection, id: &str, now: i64) -> DbResult<bool> {
    let gone = conn.execute(
        "DELETE FROM outbox WHERE id = ?1 AND status = 'queued' AND attempts = 0
         AND send_at > ?2",
        params![id, now],
    )? > 0;
    if gone {
        // An undone "Edit and resend": the failed row and its files go back first.
        restore_resend(conn, id)?;
        outbox_attachments::release(conn, id)?;
        super::projects::drop_pending_for_outbox(conn, id)?;
    }
    Ok(gone)
}

fn resend_key(new_id: &str) -> String {
    format!("resend_of:{new_id}")
}

/// "Edit and resend": move the `failed` row's files onto the new row `new_id` (from position
/// `start`) and drop the failed row, keeping a copy in `app_kv` (`resend_of:<new_id>`) so an undo
/// of the new mail ([`cancel`]) puts both back. `false` when the row is no longer `failed`.
pub fn take_for_resend(
    conn: &Connection,
    failed_id: &str,
    new_id: &str,
    start: usize,
    drop: &[String],
) -> DbResult<bool> {
    let Some(row) = get(conn, failed_id)?.filter(|r| r.status == OutboxStatus::Failed) else {
        return Ok(false);
    };
    let files: Vec<String> = outbox_attachments::list(conn, failed_id)?
        .into_iter()
        .map(|m| m.id)
        .filter(|id| !drop.contains(id))
        .collect();
    // Files removed in the form (fix WP-2) stay on the failed row's id, so an undo brings them
    // back with it; they are deleted once that resend is no longer queued (below).
    for (i, id) in files.iter().enumerate() {
        conn.execute(
            "UPDATE outbox_attachments SET outbox_id = ?2, pos = ?3 WHERE id = ?1",
            params![id, new_id, (start + i) as i64],
        )?;
    }
    conn.execute("DELETE FROM outbox WHERE id = ?1", [failed_id])?;
    // Copies of resends that are no longer queued (sent, failed, cancelled) are not needed,
    // nor the files removed from them.
    conn.execute(
        "DELETE FROM outbox_attachments WHERE outbox_id IN (
           SELECT json_extract(value, '$.id') FROM app_kv WHERE key LIKE 'resend_of:%'
             AND substr(key, 11) NOT IN (SELECT id FROM outbox WHERE status = 'queued'))
           AND outbox_id NOT IN (SELECT id FROM outbox)",
        [],
    )?;
    conn.execute(
        "DELETE FROM app_kv WHERE key LIKE 'resend_of:%'
           AND substr(key, 11) NOT IN (SELECT id FROM outbox WHERE status = 'queued')",
        [],
    )?;
    let v = serde_json::json!({
        "id": row.id, "from": row.from_identity, "payload": row.payload_json,
        "send_at": row.send_at, "attempts": row.attempts, "error": row.last_error, "files": files,
    });
    conn.execute(
        "INSERT INTO app_kv (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![resend_key(new_id), v.to_string()],
    )?;
    Ok(true)
}

/// Undo of a resend (`new_id` was just cancelled): the failed row comes back with its files.
fn restore_resend(conn: &Connection, new_id: &str) -> DbResult<()> {
    let key = resend_key(new_id);
    let Some(raw) = conn
        .query_row("SELECT value FROM app_kv WHERE key = ?1", [&key], |r| {
            r.get::<_, String>(0)
        })
        .optional()?
    else {
        return Ok(());
    };
    conn.execute("DELETE FROM app_kv WHERE key = ?1", [&key])?;
    let v: serde_json::Value = serde_json::from_str(&raw).unwrap_or_default();
    let Some(id) = v["id"].as_str() else {
        return Ok(());
    };
    conn.execute(
        "INSERT OR IGNORE INTO outbox (id, from_identity, payload_json, send_at, status, attempts, last_error)
         VALUES (?1, ?2, ?3, ?4, 'failed', ?5, ?6)",
        params![
            id,
            v["from"].as_str().unwrap_or_default(),
            v["payload"].as_str().unwrap_or_default(),
            v["send_at"].as_i64().unwrap_or_default(),
            v["attempts"].as_i64().unwrap_or_default(),
            v["error"].as_str(),
        ],
    )?;
    for (pos, f) in v["files"].as_array().into_iter().flatten().enumerate() {
        conn.execute(
            "UPDATE outbox_attachments SET outbox_id = ?1, pos = ?2 WHERE id = ?3 AND outbox_id = ?4",
            params![id, pos as i64, f.as_str().unwrap_or_default(), new_id],
        )?;
    }
    Ok(())
}

/// Sends that gave up (`failed`), newest first. Delivered mail that could not be filed in
/// Sent is [`list_not_filed`].
pub fn list_failed(conn: &Connection) -> DbResult<Vec<OutboxRow>> {
    let mut stmt = conn
        .prepare_cached("SELECT * FROM outbox WHERE status = 'failed' ORDER BY send_at DESC, id")?;
    let rows = stmt.query_map([], OutboxRow::from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Drop a `failed` row and delete its files. `true` if it existed.
pub fn discard_failed(conn: &Connection, id: &str) -> DbResult<bool> {
    let gone = conn.execute(
        "DELETE FROM outbox WHERE id = ?1 AND status = 'failed'",
        [id],
    )? > 0;
    if gone {
        outbox_attachments::delete_for_outbox(conn, id)?;
        super::projects::drop_pending_for_outbox(conn, id)?;
    }
    Ok(gone)
}

pub fn get(conn: &Connection, id: &str) -> DbResult<Option<OutboxRow>> {
    Ok(conn
        .query_row(
            "SELECT * FROM outbox WHERE id = ?1",
            [id],
            OutboxRow::from_row,
        )
        .optional()?)
}

/// Atomically move up to `limit` due `queued` rows to `sending` and return them.
pub fn claim_due(conn: &Connection, now: i64, limit: i64) -> DbResult<Vec<OutboxRow>> {
    let mut stmt = conn.prepare_cached(
        "UPDATE outbox SET status = 'sending'
         WHERE id IN (
            SELECT id FROM outbox WHERE status = 'queued' AND send_at <= ?1
            ORDER BY send_at, id LIMIT ?2
         )
         RETURNING *",
    )?;
    let mut rows: Vec<OutboxRow> = stmt
        .query_map(params![now, limit], OutboxRow::from_row)?
        .collect::<Result<_, _>>()?;
    rows.sort_by(|a, b| (a.send_at, &a.id).cmp(&(b.send_at, &b.id)));
    Ok(rows)
}

fn set_status(
    conn: &Connection,
    id: &str,
    status: OutboxStatus,
    err: Option<&str>,
) -> DbResult<bool> {
    Ok(conn.execute(
        "UPDATE outbox SET status = ?2, last_error = ?3 WHERE id = ?1",
        params![id, status.as_str(), err],
    )? > 0)
}

/// Provider send and IMAP APPEND both succeeded.
/// The attached files are no longer needed (they fed the APPEND) and are deleted.
pub fn mark_sent(conn: &Connection, id: &str) -> DbResult<bool> {
    let ok = set_status(conn, id, OutboxStatus::Sent, None)?;
    if ok {
        outbox_attachments::delete_for_outbox(conn, id)?;
    }
    Ok(ok)
}

/// Provider accepted the mail; APPEND to Sent Mail pending or failed. Never re-send.
pub fn mark_sent_unarchived(conn: &Connection, id: &str, err: &str) -> DbResult<bool> {
    set_status(conn, id, OutboxStatus::SentUnarchived, Some(err))
}

/// Permanent failure (non-retryable provider error or attempts exhausted). The files stay
/// for "Edit and resend" until [`discard_failed`].
pub fn mark_failed(conn: &Connection, id: &str, err: &str) -> DbResult<bool> {
    conn.execute(
        "UPDATE outbox SET attempts = attempts + 1 WHERE id = ?1",
        [id],
    )?;
    set_status(conn, id, OutboxStatus::Failed, Some(err))
}

/// Record a failed provider attempt: requeue with backoff, or `failed` once
/// [`MAX_ATTEMPTS`] is reached. Returns the resulting status.
pub fn mark_retry(
    conn: &Connection,
    id: &str,
    err: &str,
    now: i64,
) -> DbResult<Option<OutboxStatus>> {
    let attempts: Option<i64> = conn
        .query_row(
            "UPDATE outbox SET attempts = attempts + 1, last_error = ?2 WHERE id = ?1
             RETURNING attempts",
            params![id, err],
            |r| r.get(0),
        )
        .optional()?;
    let Some(attempts) = attempts else {
        return Ok(None);
    };
    if attempts >= MAX_ATTEMPTS {
        set_status(conn, id, OutboxStatus::Failed, Some(err))?;
        return Ok(Some(OutboxStatus::Failed));
    }
    conn.execute(
        "UPDATE outbox SET status = 'queued', send_at = ?2 WHERE id = ?1",
        params![id, now + backoff_secs(attempts)],
    )?;
    Ok(Some(OutboxStatus::Queued))
}

/// Rows whose Sent-Mail APPEND still needs retrying.
pub fn list_sent_unarchived(conn: &Connection) -> DbResult<Vec<OutboxRow>> {
    let mut stmt = conn.prepare_cached(
        "SELECT * FROM outbox WHERE status = 'sent_unarchived' ORDER BY send_at, id",
    )?;
    let rows = stmt.query_map([], OutboxRow::from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// `sent_unarchived` rows whose next APPEND is due and that have tries left.
pub fn list_append_due(conn: &Connection, now: i64) -> DbResult<Vec<OutboxRow>> {
    let mut stmt = conn.prepare_cached(
        "SELECT * FROM outbox WHERE status = 'sent_unarchived' AND append_next_at <= ?1
         AND append_tries < ?2 ORDER BY send_at, id",
    )?;
    let rows = stmt.query_map(params![now, MAX_APPEND_TRIES], OutboxRow::from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Record a failed Sent-Mail APPEND (the mail was delivered): `sent_unarchived`, one more
/// try, next one after [`append_backoff_secs`]. Returns the tries so far.
pub fn mark_append_failed(conn: &Connection, id: &str, err: &str, now: i64) -> DbResult<i64> {
    let tries: Option<i64> = conn
        .query_row(
            "UPDATE outbox SET status = 'sent_unarchived', last_error = ?2,
                append_tries = append_tries + 1 WHERE id = ?1
             RETURNING append_tries",
            params![id, err],
            |r| r.get(0),
        )
        .optional()?;
    let tries = tries.unwrap_or(0);
    conn.execute(
        "UPDATE outbox SET append_next_at = ?2 WHERE id = ?1",
        params![id, now.saturating_add(append_backoff_secs(tries))],
    )?;
    Ok(tries)
}

/// Delivered mail whose Sent copy gave up after [`MAX_APPEND_TRIES`], newest first.
pub fn list_not_filed(conn: &Connection) -> DbResult<Vec<OutboxRow>> {
    let mut stmt = conn.prepare_cached(
        "SELECT * FROM outbox WHERE status = 'sent_unarchived' AND append_tries >= ?1
         ORDER BY send_at DESC, id",
    )?;
    let rows = stmt.query_map([MAX_APPEND_TRIES], OutboxRow::from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Retry filing a delivered mail: tries and wait reset, so the worker's next APPEND pass
/// takes it. Never touches the provider send. `true` if the row is `sent_unarchived`.
pub fn refile(conn: &Connection, id: &str) -> DbResult<bool> {
    Ok(conn.execute(
        "UPDATE outbox SET append_tries = 0, append_next_at = 0
         WHERE id = ?1 AND status = 'sent_unarchived'",
        [id],
    )? > 0)
}

/// Queued rows scheduled beyond the Undo window (send later), soonest first.
pub fn list_scheduled(conn: &Connection, now: i64) -> DbResult<Vec<OutboxRow>> {
    let mut stmt = conn.prepare_cached(
        "SELECT * FROM outbox WHERE status = 'queued' AND attempts = 0 AND send_at > ?1 ORDER BY send_at, id",
    )?;
    let rows = stmt.query_map([now + UNDO_DELAY_SECS], OutboxRow::from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Send a scheduled row now: `send_at = now` while it is still `queued` and in the future.
pub fn send_now(conn: &Connection, id: &str, now: i64) -> DbResult<bool> {
    Ok(conn.execute(
        "UPDATE outbox SET send_at = ?2 WHERE id = ?1 AND status = 'queued' AND attempts = 0
         AND send_at > ?2",
        params![id, now],
    )? > 0)
}

/// Startup recovery: rows stuck in `sending` after a crash go back to `queued`.
/// Provider success is recorded (`sent_unarchived`) before the APPEND, so only a
/// crash in the short window between provider-accept and that write can cause
/// one duplicate send; losing mail silently is considered worse.
pub fn recover_stale_sending(conn: &Connection) -> DbResult<usize> {
    Ok(conn.execute(
        "UPDATE outbox SET status = 'queued' WHERE status = 'sending'",
        [],
    )?)
}

// ---- v20 WP-D: sidebar counts --------------------------------------------------------

/// Scheduled sends (queued, still in the future; same rows as [`list_scheduled`]).
pub fn count_scheduled(conn: &Connection, now: i64) -> DbResult<i64> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM outbox WHERE status = 'queued' AND attempts = 0 AND send_at > ?1",
        [now + UNDO_DELAY_SECS],
        |r| r.get(0),
    )?)
}

/// Sends that gave up (`failed`) plus delivered mail not filed in Sent ([`list_not_filed`]).
pub fn count_failed(conn: &Connection) -> DbResult<i64> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM outbox WHERE status = 'failed'
            OR (status = 'sent_unarchived' AND append_tries >= ?1)",
        [MAX_APPEND_TRIES],
        |r| r.get(0),
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;

    #[test]
    fn enqueue_cancel_claim() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let now = 1_000;
            let a = enqueue(c, "me@a.com", "{}", now + UNDO_DELAY_SECS)?;
            let b = enqueue(c, "me@a.com", "{}", now + 5)?;
            let r = get(c, &a)?.unwrap();
            assert_eq!((r.status, r.attempts), (OutboxStatus::Queued, 0));

            // Undo before due.
            assert!(cancel(c, &a, now)?);
            assert!(get(c, &a)?.is_none());
            assert!(!cancel(c, &a, now)?);

            // Not due yet.
            assert!(claim_due(c, now, 10)?.is_empty());
            // Undo after due is refused.
            assert!(!cancel(c, &b, now + 5)?);

            let claimed = claim_due(c, now + 5, 10)?;
            assert_eq!(claimed.len(), 1);
            assert_eq!(claimed[0].id, b);
            assert_eq!(claimed[0].status, OutboxStatus::Sending);
            // Already claimed: not claimable again, not cancellable.
            assert!(claim_due(c, now + 100, 10)?.is_empty());
            assert!(!cancel(c, &b, now)?);

            assert!(mark_sent(c, &b)?);
            assert_eq!(get(c, &b)?.unwrap().status, OutboxStatus::Sent);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn failed_rows_list_and_discard() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let old = enqueue(c, "me@a.com", "{}", 10)?;
            let new = enqueue(c, "me@a.com", "{}", 20)?;
            let ok = enqueue(c, "me@a.com", "{}", 30)?;
            mark_failed(c, &old, "boom")?;
            mark_failed(c, &new, "bang")?;
            let ids: Vec<String> = list_failed(c)?.into_iter().map(|r| r.id).collect();
            assert_eq!(ids, vec![new.clone(), old.clone()]);
            assert!(!discard_failed(c, &ok)?, "queued rows are not discardable");
            assert!(discard_failed(c, &old)?);
            assert!(!discard_failed(c, &old)?);
            assert!(get(c, &old)?.is_none() && get(c, &ok)?.is_some());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn files_follow_the_row_lifecycle() {
        use crate::sender::Attachment;
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let up = outbox_attachments::insert_pending(c, "a.bin", "x/y", b"A", 1)?;
            let a = enqueue(c, "me@a.com", "{}", 100)?;
            outbox_attachments::attach(c, &a, std::slice::from_ref(&up.id))?;
            // Undo: released back to pending.
            assert!(cancel(c, &a, 0)?);
            assert!(outbox_attachments::pending_meta(c, std::slice::from_ref(&up.id))?.is_some());
            // Send: files stay through the provider send and APPEND, gone once `sent`.
            let b = enqueue(c, "me@a.com", "{}", 0)?;
            outbox_attachments::attach(c, &b, std::slice::from_ref(&up.id))?;
            let fwd = Attachment {
                filename: "f".into(),
                content_type: "x/y".into(),
                data: vec![1],
            };
            outbox_attachments::add_forwarded(c, &b, 1, &fwd, 1)?;
            claim_due(c, 10, 10)?;
            mark_sent_unarchived(c, &b, "append pending")?;
            assert_eq!(outbox_attachments::load(c, &b)?.len(), 2);
            mark_sent(c, &b)?;
            assert!(outbox_attachments::load(c, &b)?.is_empty());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn claim_respects_limit_and_order() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let ids: Vec<String> = (0..5)
                .map(|i| enqueue(c, "me@a.com", "{}", 100 - i))
                .collect::<Result<_, _>>()?;
            let first = claim_due(c, 1_000, 2)?;
            assert_eq!(
                first.iter().map(|r| r.send_at).collect::<Vec<_>>(),
                vec![96, 97]
            );
            assert_eq!(claim_due(c, 1_000, 10)?.len(), 3);
            assert_eq!(recover_stale_sending(c)?, 5);
            assert_eq!(get(c, &ids[0])?.unwrap().status, OutboxStatus::Queued);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn retry_backoff_then_failed() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let id = enqueue(c, "me@a.com", "{}", 0)?;
            for attempt in 1..MAX_ATTEMPTS {
                assert_eq!(claim_due(c, i64::MAX, 1)?.len(), 1);
                assert_eq!(
                    mark_retry(c, &id, "503", 1_000)?,
                    Some(OutboxStatus::Queued)
                );
                let r = get(c, &id)?.unwrap();
                assert_eq!(r.attempts, attempt);
                assert_eq!(r.send_at, 1_000 + backoff_secs(attempt));
                assert_eq!(r.last_error.as_deref(), Some("503"));
            }
            claim_due(c, i64::MAX, 1)?;
            assert_eq!(
                mark_retry(c, &id, "503", 1_000)?,
                Some(OutboxStatus::Failed)
            );
            assert_eq!(get(c, &id)?.unwrap().attempts, MAX_ATTEMPTS);
            assert_eq!(mark_retry(c, "nope", "x", 0)?, None);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn unarchived_and_failed() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let a = enqueue(c, "me@a.com", "{}", 0)?;
            let b = enqueue(c, "me@a.com", "{}", 0)?;
            claim_due(c, 10, 10)?;
            mark_sent_unarchived(c, &a, "APPEND timeout")?;
            mark_failed(c, &b, "422 invalid recipient")?;
            let un = list_sent_unarchived(c)?;
            assert_eq!(un.len(), 1);
            assert_eq!(un[0].id, a);
            assert!(claim_due(c, i64::MAX, 10)?.is_empty(), "never re-sent");
            let fb = get(c, &b)?.unwrap();
            assert_eq!((fb.status, fb.attempts), (OutboxStatus::Failed, 1));
            assert_eq!(backoff_secs(1), 30);
            assert_eq!(backoff_secs(3), 120);
            assert_eq!(backoff_secs(50), 3600);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn scheduled_list_and_send_now() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let now = 1_000;
            let undo = enqueue(c, "me@a.com", "{}", now + UNDO_DELAY_SECS)?;
            let later = enqueue(c, "me@a.com", "{}", now + 7_200)?;
            let sooner = enqueue(c, "me@a.com", "{}", now + 3_600)?;
            let ids: Vec<String> = list_scheduled(c, now)?.into_iter().map(|r| r.id).collect();
            assert_eq!(
                ids,
                vec![sooner.clone(), later.clone()],
                "undo-window rows excluded"
            );

            assert!(send_now(c, &later, now)?);
            assert_eq!(get(c, &later)?.unwrap().send_at, now);
            assert!(!send_now(c, &later, now)?, "no longer in the future");
            assert!(!cancel(c, &later, now)?, "due: undo refused");
            assert!(cancel(c, &sooner, now)?, "far-future rows cancel");
            assert!(!send_now(c, "nope", now)?);
            assert_eq!(
                claim_due(c, now, 10)?.len(),
                1,
                "only the sent-now row is due"
            );
            assert!(get(c, &undo)?.is_some());

            // A row that already failed an attempt (retrying) is not "scheduled".
            let retry = enqueue(c, "me@a.com", "{}", now + 9_000)?;
            c.execute("UPDATE outbox SET attempts = 1 WHERE id = ?1", [&retry])?;
            assert!(list_scheduled(c, now)?.iter().all(|r| r.id != retry));
            assert!(!send_now(c, &retry, now)?);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn append_backoff_schedule() {
        let got: Vec<i64> = (1..=9).map(append_backoff_secs).collect();
        assert_eq!(got, [30, 60, 120, 240, 480, 960, 1920, 3600, 3600]);
        assert_eq!(append_backoff_secs(0), 30);
        assert_eq!(append_backoff_secs(MAX_APPEND_TRIES), 3600);
    }

    #[test]
    fn append_failures_back_off_then_not_filed() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let id = enqueue(c, "me@a.com", "{}", 0)?;
            claim_due(c, 10, 1)?;
            mark_sent_unarchived(c, &id, "append pending")?;
            let mut now = 1_000;
            for n in 1..=MAX_APPEND_TRIES {
                let due: Vec<String> = list_append_due(c, now)?.into_iter().map(|r| r.id).collect();
                assert_eq!(due, std::slice::from_ref(&id), "try {n} is due");
                mark_append_failed(c, &id, "APPEND timed out", now)?;
                assert!(
                    list_append_due(c, now)?.is_empty(),
                    "not due right after a failure"
                );
                assert_eq!(count_failed(c)?, i64::from(n == MAX_APPEND_TRIES));
                now += append_backoff_secs(n);
            }
            assert!(
                list_append_due(c, i64::MAX)?.is_empty(),
                "gave up after {MAX_APPEND_TRIES}"
            );
            let nf = list_not_filed(c)?;
            assert_eq!(nf.len(), 1);
            assert_eq!(nf[0].status, OutboxStatus::SentUnarchived);
            assert!(claim_due(c, i64::MAX, 10)?.is_empty(), "never re-sent");
            assert!(
                !discard_failed(c, &id)?,
                "a delivered mail is not discardable"
            );

            assert!(refile(c, &id)?);
            assert!(list_not_filed(c)?.is_empty());
            assert_eq!(count_failed(c)?, 0);
            assert_eq!(list_append_due(c, now)?.len(), 1);
            assert!(!refile(c, "nope")?);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn failed_send_keeps_files_until_discard() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let a = enqueue(c, "me@a.com", "{}", 0)?;
            let up = outbox_attachments::insert_pending(c, "a.bin", "x/y", b"A", 1)?;
            outbox_attachments::attach(c, &a, std::slice::from_ref(&up.id))?;
            mark_failed(c, &a, "422")?;
            assert_eq!(outbox_attachments::load(c, &a)?.len(), 1, "kept on failure");

            let b = enqueue(c, "me@a.com", "{}", 0)?;
            let up2 = outbox_attachments::insert_pending(c, "b.bin", "x/y", b"B", 1)?;
            outbox_attachments::attach(c, &b, std::slice::from_ref(&up2.id))?;
            for _ in 0..MAX_ATTEMPTS {
                claim_due(c, i64::MAX, 1)?;
                mark_retry(c, &b, "503", 0)?;
            }
            assert_eq!(get(c, &b)?.unwrap().status, OutboxStatus::Failed);
            assert_eq!(
                outbox_attachments::load(c, &b)?.len(),
                1,
                "kept after retries"
            );

            assert!(discard_failed(c, &a)?);
            assert!(outbox_attachments::load(c, &a)?.is_empty());
            assert!(
                outbox_attachments::pending_meta(c, std::slice::from_ref(&up.id))?.is_none(),
                "deleted, not released to pending"
            );
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn far_future_row_survives_recovery() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let id = enqueue(c, "me@a.com", "{}", 1_000 + 86_400 * 300)?;
            assert_eq!(recover_stale_sending(c)?, 0);
            assert!(claim_due(c, 1_000, 10)?.is_empty());
            assert_eq!(get(c, &id)?.unwrap().status, OutboxStatus::Queued);
            Ok(())
        })
        .unwrap();
    }
}
