//! Gmail size labels for archived threads (migration 042).
//!
//! A thread in Done (not trashed) gets one label by its total size (`threads.size_bytes`, the
//! sum of `messages.size` = RFC822.SIZE, kept by triggers): `Size/10MB+`, `Size/5MB+` or
//! `Size/1MB+` (MiB). Any other container: none. `threads.size_label` holds what was mirrored
//! to Gmail; [`reconcile`] queues `imap_queue` label rows for threads where it differs from the
//! wanted label (partial index `idx_threads_size_due`). Sizes of messages stored before 042 are
//! filled by a background `UID FETCH (RFC822.SIZE)` pass ([`backfill_batch`] / [`record_sizes`]);
//! labels are reconciled only once that pass is done.

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::DbResult;
use super::imap_queue::{self, Op};

pub const LABEL_10: &str = "Size/10MB+";
pub const LABEL_5: &str = "Size/5MB+";
pub const LABEL_1: &str = "Size/1MB+";
/// Every size label, largest first.
pub const ALL: [&str; 3] = [LABEL_10, LABEL_5, LABEL_1];

const MIB: i64 = 1024 * 1024;

/// Wanted label of a thread (SQL over `threads`). Must stay identical to the `WHERE` of
/// `idx_threads_size_due` in `migrations/042_size_labels.sql`.
pub const WANTED: &str = "(CASE
    WHEN trashed_at IS NOT NULL THEN size_label
    WHEN container <> 'done' THEN NULL
    WHEN size_bytes > 10485760 THEN 'Size/10MB+'
    WHEN size_bytes > 5242880 THEN 'Size/5MB+'
    WHEN size_bytes > 1048576 THEN 'Size/1MB+'
    ELSE NULL END)";

/// The size label for a thread of `bytes` total (Done only).
pub fn bucket(bytes: i64) -> Option<&'static str> {
    if bytes > 10 * MIB {
        Some(LABEL_10)
    } else if bytes > 5 * MIB {
        Some(LABEL_5)
    } else if bytes > MIB {
        Some(LABEL_1)
    } else {
        None
    }
}

/// One thread whose mirrored size label is out of date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Due {
    pub gm_thrid: i64,
    pub applied: Option<String>,
    pub wanted: Option<String>,
}

/// Threads whose wanted label differs from `size_label` (uses `idx_threads_size_due`).
pub fn due(conn: &Connection, limit: usize) -> DbResult<Vec<Due>> {
    let sql = format!(
        "SELECT gm_thrid, size_label, {WANTED} FROM threads INDEXED BY idx_threads_size_due
         WHERE size_label IS NOT {WANTED} LIMIT ?1"
    );
    let rows = conn
        .prepare_cached(&sql)?
        .query_map([limit as i64], |r| {
            Ok(Due {
                gm_thrid: r.get(0)?,
                applied: r.get(1)?,
                wanted: r.get(2)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

/// Queue the Gmail label change of up to `limit` due threads (one `imap_queue` row each, whole
/// thread; rows with equal add / remove share a STORE when run), mirror it on the stored
/// messages and record the label. Does nothing until the size backfill is done. Returns the
/// number of threads relabeled.
pub fn reconcile(conn: &Connection, now: i64, limit: usize) -> DbResult<usize> {
    if !backfill_done(conn)? {
        return Ok(0);
    }
    let list = due(conn, limit)?;
    if list.is_empty() {
        return Ok(0);
    }
    let tx = conn.unchecked_transaction()?;
    for d in &list {
        let add: Vec<String> = d.wanted.iter().cloned().collect();
        let remove: Vec<String> = ALL
            .iter()
            .filter(|l| d.wanted.as_deref() != Some(**l))
            .map(|l| l.to_string())
            .collect();
        super::workflow::edit_message_labels(&tx, d.gm_thrid, &add, &remove)?;
        imap_queue::push(
            &tx,
            Some(d.gm_thrid),
            &Op::Labels {
                uids: Vec::new(),
                add,
                remove,
            },
            now,
        )?;
        tx.execute(
            "UPDATE threads SET size_label = ?2 WHERE gm_thrid = ?1",
            params![d.gm_thrid, d.wanted],
        )?;
    }
    tx.commit()?;
    Ok(list.len())
}

// ---- size backfill -------------------------------------------------------------

/// `app_kv` key of the size backfill marker.
pub const BACKFILL_KEY: &str = "size_backfill";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marker {
    /// Highest `messages.id` already asked for.
    pub after: i64,
    pub done: bool,
}

pub fn read_marker(conn: &Connection) -> DbResult<Marker> {
    let v: Option<String> = conn
        .query_row(
            "SELECT value FROM app_kv WHERE key = ?1",
            [BACKFILL_KEY],
            |r| r.get(0),
        )
        .optional()?;
    Ok(v.and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default())
}

fn write_marker(conn: &Connection, m: Marker) -> DbResult<()> {
    conn.execute(
        "INSERT INTO app_kv (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![BACKFILL_KEY, serde_json::to_string(&m)?],
    )?;
    Ok(())
}

pub fn backfill_done(conn: &Connection) -> DbResult<bool> {
    Ok(read_marker(conn)?.done)
}

/// Next `(messages.id, imap_uid)` rows without a size after the marker, oldest first. Empty:
/// the backfill is done (marked here).
pub fn backfill_batch(conn: &Connection, limit: usize) -> DbResult<Vec<(i64, u32)>> {
    let m = read_marker(conn)?;
    if m.done {
        return Ok(Vec::new());
    }
    let rows: Vec<(i64, u32)> = conn
        .prepare_cached(
            "SELECT id, imap_uid FROM messages WHERE id > ?1 AND size IS NULL
             ORDER BY id LIMIT ?2",
        )?
        .query_map(params![m.after, limit as i64], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?
        .collect::<Result<_, _>>()?;
    if rows.is_empty() {
        write_marker(conn, Marker { done: true, ..m })?;
    }
    Ok(rows)
}

/// Store fetched `(uid, size)` pairs for messages still without a size and move the marker
/// past `last_id` (UIDs Gmail no longer has stay NULL and are not asked again).
pub fn record_sizes(conn: &Connection, sizes: &[(u32, u64)], last_id: i64) -> DbResult<()> {
    let tx = conn.unchecked_transaction()?;
    for (uid, size) in sizes {
        tx.execute(
            "UPDATE messages SET size = ?2 WHERE imap_uid = ?1 AND size IS NULL",
            params![uid, *size as i64],
        )?;
    }
    let m = read_marker(&tx)?;
    write_marker(
        &tx,
        Marker {
            after: m.after.max(last_id),
            done: false,
        },
    )?;
    tx.commit()?;
    Ok(())
}

/// Set one message's size (ingest). The triggers update `threads.size_bytes`.
pub fn set_size(conn: &Connection, gm_msgid: i64, size: u64) -> DbResult<()> {
    conn.execute(
        "UPDATE messages SET size = ?2 WHERE gm_msgid = ?1 AND size IS NOT ?2",
        params![gm_msgid, size as i64],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests;
