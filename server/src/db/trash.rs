//! Delete (trash) storage: `threads.trashed_at` hides a thread from every list; a commit
//! claims it (`trash_committed`) for the Gmail move and then purges it locally.
//! Report spam is the same flow with `threads.trash_dest = 'junk'` (Gmail's Spam).

use rusqlite::{Connection, OptionalExtension, params};

use super::{DbResult, now_unix};
use crate::imap::MoveDest;

/// Mark a thread trashed now (kept when already trashed). `false` = unknown thread.
pub fn trash(conn: &Connection, gm_thrid: i64) -> DbResult<bool> {
    trash_to(conn, gm_thrid, MoveDest::Trash)
}

/// Like [`trash`], moving to `dest` after the undo window (`Junk` = report spam). An
/// already trashed thread keeps its destination.
pub fn trash_to(conn: &Connection, gm_thrid: i64, dest: MoveDest) -> DbResult<bool> {
    let d = (dest == MoveDest::Junk).then_some("junk");
    if conn.execute(
        "UPDATE threads SET trashed_at = ?2, trash_dest = ?3
         WHERE gm_thrid = ?1 AND trashed_at IS NULL",
        params![gm_thrid, now_unix(), d],
    )? > 0
    {
        // A thread restored in Gmail after an earlier delete: forget the old commit.
        release(conn, gm_thrid)?;
        return Ok(true);
    }
    Ok(super::threads::get_thread(conn, gm_thrid)?.is_some())
}

/// Outcome of [`untrash`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Untrash {
    /// Visible again (or was never trashed).
    Restored,
    /// Already handed to Gmail (moved to Trash, or the move is running).
    Committed,
    NotFound,
}

pub fn untrash(conn: &Connection, gm_thrid: i64) -> DbResult<Untrash> {
    let committed = conn
        .query_row(
            "SELECT 1 FROM trash_committed WHERE gm_thrid = ?1",
            [gm_thrid],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    let trashed: Option<Option<i64>> = conn
        .query_row(
            "SELECT trashed_at FROM threads WHERE gm_thrid = ?1",
            [gm_thrid],
            |r| r.get(0),
        )
        .optional()?;
    Ok(match trashed {
        None if committed => Untrash::Committed,
        None => Untrash::NotFound,
        Some(Some(_)) if committed => Untrash::Committed,
        Some(_) => {
            conn.execute(
                "UPDATE threads SET trashed_at = NULL, trash_dest = NULL WHERE gm_thrid = ?1",
                [gm_thrid],
            )?;
            Untrash::Restored
        }
    })
}

/// Trashed threads whose undo window (`delay` seconds) has passed at `now`.
pub fn due(conn: &Connection, delay: i64, now: i64) -> DbResult<Vec<i64>> {
    let mut stmt = conn.prepare_cached(
        "SELECT gm_thrid FROM threads WHERE trashed_at IS NOT NULL AND trashed_at + ?1 <= ?2
         ORDER BY trashed_at",
    )?;
    let rows = stmt.query_map(params![delay, now], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Claim a due thread for the Gmail move: returns its IMAP UIDs, or `None` when it is
/// no longer trashed or still inside the undo window.
pub fn claim(conn: &Connection, gm_thrid: i64, delay: i64, now: i64) -> DbResult<Option<Vec<u32>>> {
    let due = conn
        .query_row(
            "SELECT 1 FROM threads WHERE gm_thrid = ?1 AND trashed_at IS NOT NULL
             AND trashed_at + ?2 <= ?3",
            params![gm_thrid, delay, now],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    if !due {
        return Ok(None);
    }
    conn.execute(
        "INSERT OR REPLACE INTO trash_committed (gm_thrid, committed_at) VALUES (?1, ?2)",
        params![gm_thrid, now],
    )?;
    Ok(Some(super::threads::thread_uids(conn, gm_thrid)?))
}

/// Where a trashed thread goes: `Junk` when reported as spam, else `Trash`.
pub fn dest(conn: &Connection, gm_thrid: i64) -> DbResult<MoveDest> {
    let d: Option<Option<String>> = conn
        .query_row(
            "SELECT trash_dest FROM threads WHERE gm_thrid = ?1",
            [gm_thrid],
            |r| r.get(0),
        )
        .optional()?;
    Ok(match d.flatten().as_deref() {
        Some("junk") => MoveDest::Junk,
        _ => MoveDest::Trash,
    })
}

/// The Gmail move failed: drop the claim (undo possible again; the sweep retries).
pub fn release(conn: &Connection, gm_thrid: i64) -> DbResult<()> {
    conn.execute(
        "DELETE FROM trash_committed WHERE gm_thrid = ?1",
        [gm_thrid],
    )?;
    Ok(())
}

/// The thread is in Gmail's Trash: delete it locally (messages, labels, FTS rows, AI
/// cache and invites cascade).
pub fn purge(conn: &Connection, gm_thrid: i64) -> DbResult<bool> {
    Ok(conn.execute("DELETE FROM threads WHERE gm_thrid = ?1", [gm_thrid])? > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::threads::{NewMessage, upsert_message};
    use crate::db::{Container, Db};

    #[test]
    fn trash_claim_release_purge() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let m = NewMessage {
                gm_msgid: 1,
                gm_thrid: 10,
                imap_uid: 7,
                subject: "s".into(),
                body_text: "unique words".into(),
                ..Default::default()
            };
            upsert_message(c, &m, Container::Feed)?;
            assert!(!trash(c, 99)?);
            assert!(trash(c, 10)?);
            let now = now_unix();
            assert!(due(c, 10, now)?.is_empty());
            assert_eq!(claim(c, 10, 10, now)?, None);
            assert_eq!(due(c, 10, now + 10)?, vec![10]);
            assert_eq!(claim(c, 10, 10, now + 10)?, Some(vec![7]));
            assert_eq!(untrash(c, 10)?, Untrash::Committed);
            release(c, 10)?;
            assert_eq!(untrash(c, 10)?, Untrash::Restored);
            assert!(due(c, 0, now + 10)?.is_empty());
            trash(c, 10)?;
            claim(c, 10, 0, now + 1)?;
            assert!(purge(c, 10)?);
            assert_eq!(untrash(c, 10)?, Untrash::Committed);
            assert_eq!(untrash(c, 11)?, Untrash::NotFound);
            let n: i64 = c.query_row(
                "SELECT COUNT(*) FROM messages_fts WHERE messages_fts MATCH 'unique'",
                [],
                |r| r.get(0),
            )?;
            assert_eq!(n, 0);
            Ok(())
        })
        .unwrap();
    }
}
