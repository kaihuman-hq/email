//! Feed and Records leave the Gmail inbox (zero round 2). New moves drop `\Inbox` through
//! `imap::sync::thread_move_delta` / `label_delta`; this one-time pass does the same for mail
//! that was already in Feed or Records: one whole-thread `imap_queue` row each, mirrored on
//! the stored messages. Marker `app_kv` `inbox_out_v1` once nothing is left.

use rusqlite::{Connection, OptionalExtension, params};

use super::DbResult;
use super::imap_queue::{self, Op};
use crate::imap::labels::INBOX;

const KEY: &str = "inbox_out_v1";

fn done(conn: &Connection) -> DbResult<bool> {
    Ok(conn
        .query_row("SELECT 1 FROM app_kv WHERE key = ?1", [KEY], |_| Ok(()))
        .optional()?
        .is_some())
}

/// Queue `\Inbox` removal for up to `limit` Feed / Records threads that still carry it.
/// Returns how many were queued; sets the marker when none were left.
pub fn pass(conn: &Connection, now: i64, limit: usize) -> DbResult<usize> {
    if done(conn)? {
        return Ok(0);
    }
    let list: Vec<i64> = conn
        .prepare(
            "SELECT t.gm_thrid FROM threads t
             WHERE t.container IN ('feed', 'paper-trail') AND t.trashed_at IS NULL
               AND EXISTS (SELECT 1 FROM messages m, json_each(m.labels_json) j
                           WHERE m.gm_thrid = t.gm_thrid AND j.value = ?1)
             LIMIT ?2",
        )?
        .query_map(params![INBOX, limit as i64], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let tx = conn.unchecked_transaction()?;
    let remove = vec![INBOX.to_string()];
    for &t in &list {
        super::workflow::edit_message_labels(&tx, t, &[], &remove)?;
        imap_queue::push(
            &tx,
            Some(t),
            &Op::Labels {
                uids: Vec::new(),
                add: Vec::new(),
                remove: remove.clone(),
            },
            now,
        )?;
    }
    if list.is_empty() {
        tx.execute(
            "INSERT OR REPLACE INTO app_kv (key, value) VALUES (?1, '1')",
            [KEY],
        )?;
    }
    tx.commit()?;
    Ok(list.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use crate::db::threads::{Container, NewMessage, thread_messages, upsert_message};

    fn put(c: &mut Connection, id: i64, container: Container, labels: &[&str]) {
        let m = NewMessage {
            gm_msgid: id,
            gm_thrid: id,
            imap_uid: id as u32,
            message_id_header: format!("<{id}@t>"),
            from_addr: "news@x.com".into(),
            subject: "s".into(),
            labels: labels.iter().map(|s| s.to_string()).collect(),
            received_at: 1000,
            ..NewMessage::default()
        };
        upsert_message(c, &m, container).unwrap();
    }

    #[test]
    fn feed_and_records_lose_inbox_once() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            put(c, 1, Container::Feed, &["\\Inbox", "c/feed"]);
            put(c, 2, Container::PaperTrail, &["\\Inbox", "c/paper-trail"]);
            put(c, 3, Container::NeedsAnswer, &["\\Inbox", "c/needs-answer"]);
            put(c, 4, Container::Feed, &["c/feed"]);
            assert_eq!(pass(c, 5, 10)?, 2);
            let labels = |c: &Connection, t| thread_messages(c, t).unwrap()[0].labels.clone();
            assert_eq!(labels(c, 1), vec!["c/feed"]);
            assert_eq!(labels(c, 2), vec!["c/paper-trail"]);
            assert_eq!(labels(c, 3), vec!["\\Inbox", "c/needs-answer"]);
            let rows: i64 = c.query_row("SELECT COUNT(*) FROM imap_queue", [], |r| r.get(0))?;
            assert_eq!(rows, 2);
            // Nothing left: the marker is set and later passes do nothing.
            assert_eq!(pass(c, 6, 10)?, 0);
            put(c, 5, Container::Feed, &["\\Inbox", "c/feed"]);
            assert_eq!(pass(c, 7, 10)?, 0);
            Ok(())
        })
        .unwrap();
    }
}
