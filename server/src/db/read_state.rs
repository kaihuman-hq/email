//! Read / unread per thread (bulk bar, `Shift+I` / `Shift+U`). Mark read is
//! [`super::threads::mark_thread_read`]; mark unread flips the newest message only, as Gmail does.

use rusqlite::{Connection, OptionalExtension};

use super::DbResult;
use super::threads::refresh_thread;

/// Mark the newest message of a thread unread. Returns the IMAP UIDs that changed
/// (empty when it already was unread), or `None` for an unknown thread.
pub fn mark_thread_unread(conn: &Connection, gm_thrid: i64) -> DbResult<Option<Vec<u32>>> {
    let latest: Option<(i64, u32, bool)> = conn
        .query_row(
            "SELECT id, imap_uid, is_read FROM messages WHERE gm_thrid = ?1
             ORDER BY received_at DESC, id DESC LIMIT 1",
            [gm_thrid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((id, uid, read)) = latest else {
        return Ok(None);
    };
    if !read {
        return Ok(Some(Vec::new()));
    }
    conn.execute("UPDATE messages SET is_read = 0 WHERE id = ?1", [id])?;
    refresh_thread(conn, gm_thrid)?;
    Ok(Some(vec![uid]))
}

/// Mark exactly these messages of a thread unread (undo of a mark read). UIDs of other
/// threads are ignored. Returns the UIDs that changed.
pub fn mark_uids_unread(conn: &Connection, gm_thrid: i64, uids: &[u32]) -> DbResult<Vec<u32>> {
    let mut out = Vec::new();
    let mut stmt = conn.prepare_cached(
        "UPDATE messages SET is_read = 0 WHERE gm_thrid = ?1 AND imap_uid = ?2 AND is_read = 1
         RETURNING imap_uid",
    )?;
    for uid in uids {
        let changed: Option<u32> = stmt
            .query_row(rusqlite::params![gm_thrid, uid], |r| r.get(0))
            .optional()?;
        out.extend(changed);
    }
    if !out.is_empty() {
        refresh_thread(conn, gm_thrid)?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::threads::{NewMessage, get_thread, mark_thread_read, upsert_message};
    use crate::db::{Container, Db};

    #[test]
    fn unread_flips_latest_only() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            for (msgid, uid) in [(1, 5), (2, 9)] {
                let m = NewMessage {
                    gm_msgid: msgid,
                    gm_thrid: 10,
                    imap_uid: uid,
                    is_read: true,
                    received_at: 100 + msgid,
                    ..Default::default()
                };
                upsert_message(c, &m, Container::Feed)?;
            }
            assert_eq!(mark_thread_unread(c, 99)?, None);
            assert_eq!(mark_thread_unread(c, 10)?, Some(vec![9]));
            assert_eq!(get_thread(c, 10)?.unwrap().unread_count, 1);
            assert_eq!(mark_thread_unread(c, 10)?, Some(vec![]));
            assert_eq!(mark_thread_read(c, 10)?, vec![9]);
            assert_eq!(get_thread(c, 10)?.unwrap().unread_count, 0);
            assert_eq!(mark_uids_unread(c, 10, &[5, 9, 77])?, vec![5, 9]);
            assert_eq!(get_thread(c, 10)?.unwrap().unread_count, 2);
            assert_eq!(mark_uids_unread(c, 11, &[5])?, Vec::<u32>::new());
            Ok(())
        })
        .unwrap();
    }
}
