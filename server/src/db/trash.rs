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
        Some(at) => {
            conn.execute(
                "UPDATE threads SET trashed_at = NULL, trash_dest = NULL WHERE gm_thrid = ?1",
                [gm_thrid],
            )?;
            // An undone delete is not a decision (zero plan F2).
            if let Some(at) = at {
                super::triage_log::forget_delete(conn, gm_thrid, at)?;
            }
            // A leftover write-ahead move must not run after the undo.
            super::imap_jobs::remove(conn, &move_key(gm_thrid))?;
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
    // The caller stopped waiting: the move must not run later behind an undo (the sweep
    // retries with a fresh row).
    super::imap_jobs::remove(conn, &move_key(gm_thrid))?;
    Ok(())
}

/// `imap_jobs` key of a thread's MoveOut.
fn move_key(gm_thrid: i64) -> String {
    super::imap_jobs::Job::MoveOut {
        gm_thrid,
        uids: Vec::new(),
        dest: MoveDest::Trash,
    }
    .key()
}

/// New mail from someone else arrived on a deleted thread: bring it back, like Gmail puts
/// a reply to a trashed conversation back in the Inbox, and drop any pending commit (a
/// move already running only takes the UIDs it claimed). A thread reported as spam stays
/// hidden: a new message from the same conversation is most likely more of the same, and
/// the sweep moves it to Spam with the rest. `true` = the thread was un-trashed.
pub fn revive(conn: &Connection, gm_thrid: i64) -> DbResult<bool> {
    let n = conn.execute(
        "UPDATE threads SET trashed_at = NULL, trash_dest = NULL
         WHERE gm_thrid = ?1 AND trashed_at IS NOT NULL
         AND (trash_dest IS NULL OR trash_dest <> 'junk')",
        [gm_thrid],
    )?;
    if n > 0 {
        release(conn, gm_thrid)?;
    }
    Ok(n > 0)
}

/// The claimed `uids` are in Gmail's Trash (or Spam): delete those messages locally (FTS
/// rows and invites cascade). With no message left the thread goes too (labels, AI cache
/// cascade); `true` then. Messages ingested after the claim are still in Gmail's All Mail:
/// the thread stays with them, visible again (a reported-spam thread stays hidden and
/// is left for the sweep, which moves the rest to Spam).
pub fn purge(conn: &mut Connection, gm_thrid: i64, uids: &[u32]) -> DbResult<bool> {
    let tx = conn.transaction()?;
    {
        let mut del =
            tx.prepare_cached("DELETE FROM messages WHERE gm_thrid = ?1 AND imap_uid = ?2")?;
        for uid in uids {
            del.execute(params![gm_thrid, uid])?;
        }
    }
    let left: i64 = tx.query_row(
        "SELECT COUNT(*) FROM messages WHERE gm_thrid = ?1",
        [gm_thrid],
        |r| r.get(0),
    )?;
    let gone = if left == 0 {
        tx.execute("DELETE FROM threads WHERE gm_thrid = ?1", [gm_thrid])? > 0
    } else {
        release(&tx, gm_thrid)?;
        tx.execute(
            "UPDATE threads SET trashed_at = NULL, trash_dest = NULL
             WHERE gm_thrid = ?1 AND (trash_dest IS NULL OR trash_dest <> 'junk')",
            [gm_thrid],
        )?;
        super::threads::refresh_thread(&tx, gm_thrid)?;
        false
    };
    tx.commit()?;
    Ok(gone)
}

/// `WHERE` of the trashed threads still stored: deleted (`junk = false`) or reported as spam.
fn list_where(junk: bool) -> &'static str {
    if junk {
        "t.trashed_at IS NOT NULL AND t.trash_dest = 'junk'"
    } else {
        "t.trashed_at IS NOT NULL AND coalesce(t.trash_dest, '') != 'junk'"
    }
}

/// Trashed threads not yet purged (newest mail first, keyset after `after`): the Trash view
/// (`junk = false`) or locally reported spam (`junk = true`).
pub fn list_after(
    conn: &Connection,
    junk: bool,
    after: Option<super::keyset::Cursor>,
    limit: i64,
) -> DbResult<Vec<super::threads::ThreadRow>> {
    use super::threads::{THREAD_COLS, ThreadRow};
    let (ks, kv) = super::keyset::clause(after, 2);
    let mut p: Vec<rusqlite::types::Value> = vec![limit.into()];
    p.extend(kv);
    let mut st = conn.prepare_cached(&format!(
        "SELECT {THREAD_COLS} FROM threads t WHERE {}{ks}
         ORDER BY t.last_message_at DESC, t.gm_thrid DESC LIMIT ?1",
        list_where(junk)
    ))?;
    let rows = st.query_map(rusqlite::params_from_iter(p), ThreadRow::from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Number of threads [`list_after`] lists.
pub fn count(conn: &Connection, junk: bool) -> DbResult<i64> {
    Ok(conn.query_row(
        &format!("SELECT COUNT(*) FROM threads t WHERE {}", list_where(junk)),
        [],
        |r| r.get(0),
    )?)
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
            let uids = claim(c, 10, 0, now + 1)?.unwrap();
            assert!(purge(c, 10, &uids)?);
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

    fn msg(id: i64, at: i64) -> NewMessage {
        NewMessage {
            gm_msgid: id,
            gm_thrid: 10,
            imap_uid: id as u32,
            subject: "s".into(),
            body_text: format!("body {id}"),
            received_at: at,
            ..Default::default()
        }
    }

    #[test]
    fn purge_keeps_messages_ingested_after_the_claim() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            upsert_message(c, &msg(1, 100), Container::Feed)?;
            trash(c, 10)?;
            let uids = claim(c, 10, 0, now_unix())?.unwrap();
            // A reply arrives while the move is queued.
            upsert_message(c, &msg(2, 200), Container::Feed)?;
            assert!(!purge(c, 10, &uids)?, "thread with a later message deleted");
            let left = crate::db::threads::thread_messages(c, 10)?;
            assert_eq!(left.iter().map(|m| m.gm_msgid).collect::<Vec<_>>(), vec![2]);
            let t = crate::db::threads::get_thread(c, 10)?.unwrap();
            assert_eq!(t.snippet, "body 2");
            assert_eq!(
                crate::db::threads::list_container(c, Container::Feed, 10, 0)?.len(),
                1,
                "remaining thread visible again"
            );
            // Not committed any more: a later delete starts over.
            assert_eq!(untrash(c, 10)?, Untrash::Restored);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn purge_of_spam_keeps_later_messages_hidden() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            upsert_message(c, &msg(1, 100), Container::Feed)?;
            trash_to(c, 10, MoveDest::Junk)?;
            let uids = claim(c, 10, 0, now_unix())?.unwrap();
            upsert_message(c, &msg(2, 200), Container::Feed)?;
            assert!(!purge(c, 10, &uids)?);
            // Still reported: the sweep moves the rest to Spam too.
            assert_eq!(due(c, 0, now_unix())?, vec![10]);
            assert_eq!(claim(c, 10, 0, now_unix())?, Some(vec![2]));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn revive_untrashes_but_not_spam() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            upsert_message(c, &msg(1, 100), Container::Feed)?;
            assert!(!revive(c, 10)?, "not trashed");
            trash(c, 10)?;
            claim(c, 10, 0, now_unix())?;
            assert!(revive(c, 10)?);
            assert!(due(c, 0, now_unix())?.is_empty());
            assert_eq!(untrash(c, 10)?, Untrash::Restored, "commit released");
            trash_to(c, 10, MoveDest::Junk)?;
            assert!(!revive(c, 10)?);
            assert_eq!(due(c, 0, now_unix())?, vec![10]);
            Ok(())
        })
        .unwrap();
    }
}
