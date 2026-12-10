//! Write-ahead rows for IMAP requests that are not label / flag STOREs (migration 029, fix
//! WP-4): `UID MOVE` out of All Mail and the Sent-Mail APPEND. A caller [`put`]s the row, then
//! sends the request over the channel as before (its ack still answers the caller). The worker
//! deletes the row once Gmail answered (OK or NO); a full channel, offline time or a restart
//! leaves the row, and the worker runs it on the next connect ([`list`]). Every job is
//! idempotent (a move skips messages already gone, APPEND searches for the copy first), so a
//! row that also ran from the channel is harmless.
//!
//! Reusable: a new kind (e.g. a Gmail Drafts APPEND) adds a [`Job`] variant with its own
//! [`Job::key`] and a case in the worker's `job_command` (`imap/sync.rs`).

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use super::DbResult;
use crate::imap::MoveDest;

/// One durable request (`imap_jobs.job`, serde JSON). Large payloads go in `raw`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Job {
    /// `UID MOVE` of a thread's messages into Trash / Spam.
    MoveOut {
        gm_thrid: i64,
        uids: Vec<u32>,
        dest: MoveDest,
    },
    /// APPEND of `raw` to Sent Mail (skipped when a copy with `message_id` exists).
    AppendSent {
        outbox_id: String,
        message_id: String,
    },
    /// APPEND of `raw` to Gmail Drafts (skipped when a copy with `message_id` exists); the
    /// outcome updates `gmail_drafts` for draft `key` at `rev`.
    AppendDraft {
        key: String,
        rev: i64,
        message_id: String,
    },
    /// `CREATE` of a user label (projects; an existing label is OK).
    CreateLabel { label: String },
    /// `RENAME` of a user label (Gmail relabels every message). A NO because `to` exists
    /// turns into [`Job::MergeLabel`].
    RenameLabel { from: String, to: String },
    /// `DELETE` of a user label (Gmail removes it from all mail; messages stay).
    DeleteLabel { label: String },
    /// Rename fallback: STORE `to` on every message carrying `from`, then `DELETE from`.
    MergeLabel { from: String, to: String },
}

impl Job {
    /// One row per key: a newer request for the same thread / outbox row replaces the old one.
    pub fn key(&self) -> String {
        match self {
            Job::MoveOut { gm_thrid, .. } => format!("move:{gm_thrid}"),
            Job::AppendSent { outbox_id, .. } => format!("append:{outbox_id}"),
            Job::AppendDraft { key, .. } => format!("draft:{key}"),
            Job::CreateLabel { label } => format!("label:create:{}", label.to_lowercase()),
            Job::RenameLabel { from, .. } => format!("label:rename:{}", from.to_lowercase()),
            Job::DeleteLabel { label } => format!("label:delete:{}", label.to_lowercase()),
            Job::MergeLabel { from, .. } => format!("label:merge:{}", from.to_lowercase()),
        }
    }

    /// A label job (runs before queued STOREs in a pass).
    pub fn is_label(&self) -> bool {
        matches!(
            self,
            Job::CreateLabel { .. }
                | Job::RenameLabel { .. }
                | Job::DeleteLabel { .. }
                | Job::MergeLabel { .. }
        )
    }
}

/// A stored job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    pub key: String,
    pub job: Job,
    pub raw: Option<Vec<u8>>,
}

/// Store (or replace) `job`. Returns its key.
pub fn put(conn: &Connection, job: &Job, raw: Option<&[u8]>, now: i64) -> DbResult<String> {
    let key = job.key();
    conn.execute(
        "INSERT INTO imap_jobs (key, job, raw, created_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(key) DO UPDATE SET job = excluded.job, raw = excluded.raw",
        params![key, serde_json::to_string(job)?, raw, now],
    )?;
    Ok(key)
}

/// Gmail answered the request: drop its row.
pub fn remove(conn: &Connection, key: &str) -> DbResult<()> {
    conn.execute("DELETE FROM imap_jobs WHERE key = ?1", [key])?;
    Ok(())
}

/// Rows left over (oldest first, at most `limit`), label jobs excluded ([`list_label_rows`]).
/// Unreadable rows are skipped (logged).
pub fn list(conn: &Connection, limit: usize) -> DbResult<Vec<Stored>> {
    let mut st = conn.prepare(
        "SELECT key, job, raw FROM imap_jobs WHERE key NOT LIKE 'label:%' ORDER BY id LIMIT ?1",
    )?;
    let rows = st
        .query_map([limit as i64], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<Vec<u8>>>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows
        .into_iter()
        .filter_map(|(key, job, raw)| match serde_json::from_str(&job) {
            Ok(job) => Some(Stored { key, job, raw }),
            Err(e) => {
                tracing::warn!(%key, error = %e, "imap_jobs row unreadable; skipped");
                None
            }
        })
        .collect())
}

/// The row stored under `key` now (None when gone or unreadable).
pub fn get(conn: &Connection, key: &str) -> DbResult<Option<Stored>> {
    use rusqlite::OptionalExtension;
    let row: Option<(String, Option<Vec<u8>>)> = conn
        .query_row(
            "SELECT job, raw FROM imap_jobs WHERE key = ?1",
            [key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(row.and_then(|(job, raw)| {
        serde_json::from_str(&job).ok().map(|job| Stored {
            key: key.to_string(),
            job,
            raw,
        })
    }))
}

/// Re-check `row` right before it runs: true while the same job is still stored (a row
/// removed meanwhile, e.g. by a released trash claim, must not run; a replaced one is picked
/// up by the next pass).
pub fn still_current(conn: &Connection, row: &Stored) -> DbResult<bool> {
    Ok(get(conn, &row.key)?.is_some_and(|now| now.job == row.job))
}

/// Pending label jobs in id order (unreadable rows skipped).
pub fn label_jobs(conn: &Connection) -> DbResult<Vec<Job>> {
    let mut st =
        conn.prepare_cached("SELECT job FROM imap_jobs WHERE key LIKE 'label:%' ORDER BY id")?;
    let rows: Vec<String> = st
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows
        .iter()
        .filter_map(|j| serde_json::from_str::<Job>(j).ok())
        .filter(Job::is_label)
        .collect())
}

/// Pending label rows (full [`Stored`] rows, id order).
pub fn list_label_rows(conn: &Connection, limit: usize) -> DbResult<Vec<Stored>> {
    let mut st = conn.prepare_cached(
        "SELECT key, job FROM imap_jobs WHERE key LIKE 'label:%' ORDER BY id LIMIT ?1",
    )?;
    let rows: Vec<(String, String)> = st
        .query_map([limit as i64], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows
        .into_iter()
        .filter_map(|(key, job)| {
            serde_json::from_str::<Job>(&job)
                .ok()
                .filter(Job::is_label)
                .map(|job| Stored {
                    key,
                    job,
                    raw: None,
                })
        })
        .collect())
}

/// Names Gmail may still report while label jobs are pending (`gone`: rename / merge source,
/// deleted label) and names it may not know yet (`added`: created, rename / merge target).
pub fn pending_label_names(conn: &Connection) -> DbResult<(Vec<String>, Vec<String>)> {
    let (mut gone, mut added) = (Vec::new(), Vec::new());
    for j in label_jobs(conn)? {
        match j {
            Job::CreateLabel { label } => added.push(label),
            Job::RenameLabel { from, to } | Job::MergeLabel { from, to } => {
                gone.push(from);
                added.push(to);
            }
            Job::DeleteLabel { label } => gone.push(label),
            _ => {}
        }
    }
    // A name created again after its delete is added, not gone.
    gone.retain(|g| !added.contains(g));
    Ok((gone, added))
}

/// Rows waiting.
pub fn count(conn: &Connection) -> DbResult<i64> {
    Ok(conn.query_row("SELECT COUNT(*) FROM imap_jobs", [], |r| r.get(0))?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;

    #[test]
    fn draft_job_key_and_serde_roundtrip() {
        let j = Job::AppendDraft {
            key: "new".into(),
            rev: 3,
            message_id: "<d@x>".into(),
        };
        assert_eq!(j.key(), "draft:new");
        let s = serde_json::to_string(&j).unwrap();
        assert!(s.contains("\"type\":\"append_draft\""), "{s}");
        assert_eq!(serde_json::from_str::<Job>(&s).unwrap(), j);
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            put(c, &j, Some(b"RAW"), 1)?;
            let l = list(c, 5)?;
            assert_eq!(
                (l[0].key.as_str(), l[0].raw.as_deref()),
                ("draft:new", Some(&b"RAW"[..]))
            );
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn still_current_sees_removed_and_replaced_rows() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let a = Job::MoveOut {
                gm_thrid: 7,
                uids: vec![1],
                dest: MoveDest::Trash,
            };
            put(c, &a, None, 1)?;
            let row = list(c, 5)?.remove(0);
            assert!(still_current(c, &row)?);
            let b = Job::MoveOut {
                gm_thrid: 7,
                uids: vec![1, 2],
                dest: MoveDest::Trash,
            };
            put(c, &b, None, 2)?;
            assert!(!still_current(c, &row)?, "replaced");
            crate::db::trash::release(c, 7)?;
            assert!(!still_current(c, &row)?, "released");
            assert!(get(c, "move:7")?.is_none());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn put_replaces_by_key_and_remove_drops() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let a = Job::MoveOut {
                gm_thrid: 7,
                uids: vec![1],
                dest: MoveDest::Trash,
            };
            let b = Job::MoveOut {
                gm_thrid: 7,
                uids: vec![1, 2],
                dest: MoveDest::Trash,
            };
            let s = Job::AppendSent {
                outbox_id: "o1".into(),
                message_id: "<m@x>".into(),
            };
            put(c, &a, None, 1)?;
            put(c, &s, Some(b"RAW"), 1)?;
            put(c, &b, None, 2)?;
            let l = list(c, 10)?;
            assert_eq!(l.len(), 2);
            assert_eq!(l[0].job, b, "newer request for the thread wins, order kept");
            assert_eq!(l[1].raw.as_deref(), Some(&b"RAW"[..]));
            // A released trash claim (caller timed out / undo) drops the pending move.
            crate::db::trash::release(c, 7)?;
            assert_eq!(count(c)?, 1);
            Ok(())
        })
        .unwrap();
    }
}
