//! Queries behind the Today view (`GET /today`, v21 WP-B): what is due inside one local day and
//! which Waiting threads got no answer. Both read indexes only (tests check the query plans).

use rusqlite::{Connection, params};

use super::DbResult;
use super::threads::{THREAD_COLS, ThreadRow};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DueKind {
    Reminder,
    Snooze,
}

/// A thread with a reminder or a snooze wake-up inside the window.
#[derive(Debug, Clone)]
pub struct Due {
    pub thread: ThreadRow,
    pub kind: DueKind,
    pub at: i64,
}

/// Reminders and snoozes with `from <= at < to` (unix seconds), soonest first.
pub fn due_between(conn: &Connection, from: i64, to: i64) -> DbResult<Vec<Due>> {
    let mut out = Vec::new();
    for (kind, col) in [
        (DueKind::Reminder, "remind_at"),
        (DueKind::Snooze, "snoozed_until"),
    ] {
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT {THREAD_COLS}, t.{col} FROM threads t
             WHERE t.{col} IS NOT NULL AND t.{col} >= ?1 AND t.{col} < ?2 AND t.trashed_at IS NULL
             ORDER BY t.{col}, t.gm_thrid"
        ))?;
        let rows = stmt.query_map(params![from, to], |r| {
            Ok(Due {
                thread: ThreadRow::from_row(r)?,
                kind,
                at: r.get(8)?,
            })
        })?;
        for d in rows {
            out.push(d?);
        }
    }
    out.sort_by_key(|d| (d.at, d.thread.gm_thrid));
    Ok(out)
}

/// Threads of `container` quiet since before `cutoff`, oldest first, each with whether its
/// newest message is mine.
fn quiet_in(
    conn: &Connection,
    me: &[String],
    container: &str,
    cutoff: i64,
) -> DbResult<Vec<(ThreadRow, bool)>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {THREAD_COLS},
                (SELECT m.from_addr FROM messages m WHERE m.gm_thrid = t.gm_thrid
                 ORDER BY m.received_at DESC, m.id DESC LIMIT 1)
         FROM threads t INDEXED BY idx_threads_container_date
         WHERE t.container = ?2 AND t.last_message_at < ?1 AND t.trashed_at IS NULL
         ORDER BY t.last_message_at ASC, t.gm_thrid ASC"
    ))?;
    let rows = stmt.query_map(rusqlite::params![cutoff, container], |r| {
        Ok((ThreadRow::from_row(r)?, r.get::<_, Option<String>>(8)?))
    })?;
    let mut out = Vec::new();
    for r in rows {
        let (t, from) = r?;
        let mine = from.is_some_and(|f| me.iter().any(|m| m.eq_ignore_ascii_case(&f)));
        out.push((t, mine));
    }
    Ok(out)
}

/// Waiting threads that went quiet, oldest first: my message is the newest and older than
/// `days`, or nothing at all happened for `quiet_days` (a thread set to Waiting on someone
/// else's mail, zero round 3: it sat there for weeks without a word).
pub fn stale_waiting(
    conn: &Connection,
    me: &[String],
    now: i64,
    days: i64,
    quiet_days: i64,
) -> DbResult<Vec<ThreadRow>> {
    let quiet = now - quiet_days * 86_400;
    Ok(quiet_in(conn, me, "waiting", now - days * 86_400)?
        .into_iter()
        .filter(|(t, mine)| *mine || t.last_message_at < quiet)
        .map(|(t, _)| t)
        .collect())
}

/// Needs answer threads whose newest message is a person's (not mine, no notice kind, no
/// stack, not a no-reply address) and older than `days`: replies I owe (zero round 3),
/// oldest first. Receipts and notices that still sit in Needs answer are Sweep's job.
pub fn owed_replies(
    conn: &Connection,
    me: &[String],
    now: i64,
    days: i64,
) -> DbResult<Vec<ThreadRow>> {
    let mut machine = conn.prepare_cached(
        "SELECT notice_kind IS NOT NULL OR group_key IS NOT NULL FROM threads WHERE gm_thrid = ?1",
    )?;
    let mut last_from = conn.prepare_cached(
        "SELECT from_addr FROM messages WHERE gm_thrid = ?1
         ORDER BY received_at DESC, id DESC LIMIT 1",
    )?;
    let headers = crate::workflow::Headers::new();
    let mut out = Vec::new();
    for (t, mine) in quiet_in(conn, me, "needs-answer", now - days * 86_400)? {
        if mine || machine.query_row([t.gm_thrid], |r| r.get::<_, bool>(0))? {
            continue;
        }
        let from: String = last_from.query_row([t.gm_thrid], |r| r.get(0))?;
        let facts = crate::workflow::Facts {
            from_addr: &from,
            subject: "",
            body: "",
            headers: &headers,
            bulk_hint: false,
        };
        if !crate::workflow::is_automated(&facts) {
            out.push(t);
        }
    }
    Ok(out)
}

/// First run: the Gmail backfill is still storing mail (`app_kv['backfill']`, written by the
/// sync worker as `{"done":bool,"stored":n}`). An absent or unreadable key counts as ready.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SyncState {
    #[default]
    Ready,
    /// Nothing stored yet.
    First,
    /// `n` messages stored so far.
    Syncing(i64),
}

impl SyncState {
    pub fn parse(raw: Option<&str>) -> Self {
        let Some(v) = raw.and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok()) else {
            return Self::Ready;
        };
        if v["done"].as_bool() != Some(false) {
            return Self::Ready;
        }
        match v["stored"].as_i64().unwrap_or(0) {
            n if n > 0 => Self::Syncing(n),
            _ => Self::First,
        }
    }

    pub fn ready(self) -> bool {
        self == Self::Ready
    }
}

/// First-run state from the sync worker's backfill marker (`imap::sync::read_backfill`).
pub fn sync_state(conn: &Connection) -> DbResult<SyncState> {
    Ok(match crate::imap::sync::read_backfill(conn)? {
        None | Some(crate::imap::sync::Backfill { done: true, .. }) => SyncState::Ready,
        Some(b) if b.stored <= 0 => SyncState::First,
        Some(b) => SyncState::Syncing(b.stored),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;

    fn thread(c: &Connection, id: i64, container: &str, from: &str, at: i64) {
        c.execute(
            "INSERT INTO threads (gm_thrid, subject, snippet, last_message_at, unread_count, container)
             VALUES (?1, 's', '', ?2, 0, ?3)",
            params![id, at, container],
        )
        .unwrap();
        c.execute(
            "INSERT INTO messages (gm_msgid, gm_thrid, imap_uid, message_id_header, from_addr, to_addrs, subject, body_text, received_at)
             VALUES (?1, ?1, ?1, ?2, ?3, '[]', 's', '', ?4)",
            params![id, format!("<{id}@x>"), from, at],
        )
        .unwrap();
    }

    #[test]
    fn due_only_inside_the_local_day() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            for (id, at) in [(1, 999), (2, 1000), (3, 1999), (4, 2000)] {
                thread(c, id, "done", "a@x", 10);
                c.execute(
                    "UPDATE threads SET remind_at = ?2 WHERE gm_thrid = ?1",
                    params![id, at],
                )
                .unwrap();
            }
            thread(c, 5, "done", "a@x", 10);
            c.execute(
                "UPDATE threads SET snoozed_until = 1500 WHERE gm_thrid = 5",
                [],
            )
            .unwrap();
            let ids = |from, to| -> Vec<i64> {
                due_between(c, from, to)
                    .unwrap()
                    .iter()
                    .map(|d| d.thread.gm_thrid)
                    .collect()
            };
            assert_eq!(ids(1000, 2000), vec![2, 5, 3]);
            // Two time zones around midnight see different days of the same rows.
            assert_eq!(ids(0, 1000), vec![1]);
            assert_eq!(ids(1999, 3000), vec![3, 4]);
            let d = due_between(c, 1000, 2000).unwrap();
            assert_eq!(d[1].kind, DueKind::Snooze);
            assert_eq!(d[0].kind, DueKind::Reminder);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn stale_waiting_needs_my_last_message_and_age() {
        let db = Db::open_in_memory().unwrap();
        let me = vec!["Me@x.com".to_string()];
        let now = 100 * 86_400;
        db.with_conn(|c| {
            thread(c, 1, "waiting", "me@x.com", now - 5 * 86_400);
            thread(c, 2, "waiting", "me@x.com", now - 9 * 86_400);
            thread(c, 3, "waiting", "me@x.com", now - 2 * 86_400); // too new
            thread(c, 4, "waiting", "them@x.com", now - 9 * 86_400); // they wrote last
            thread(c, 5, "done", "me@x.com", now - 9 * 86_400); // not waiting
            thread(c, 6, "waiting", "them@x.com", now - 20 * 86_400); // quiet for weeks
            let ids: Vec<i64> = stale_waiting(c, &me, now, 3, 14)
                .unwrap()
                .iter()
                .map(|t| t.gm_thrid)
                .collect();
            assert_eq!(ids, vec![6, 2, 1]);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn owed_replies_are_old_needs_answer_threads_they_wrote_last() {
        let db = Db::open_in_memory().unwrap();
        let me = vec!["me@x.com".to_string()];
        let now = 100 * 86_400;
        db.with_conn(|c| {
            thread(c, 1, "needs-answer", "ann@x.com", now - 9 * 86_400);
            thread(c, 2, "needs-answer", "bob@x.com", now - 4 * 86_400);
            thread(c, 3, "needs-answer", "cat@x.com", now - 86_400); // too new
            thread(c, 4, "needs-answer", "me@x.com", now - 9 * 86_400); // I wrote last
            thread(c, 5, "waiting", "dan@x.com", now - 9 * 86_400); // not Needs answer
            thread(c, 6, "needs-answer", "no-reply@shop.x", now - 9 * 86_400); // a machine
            thread(c, 7, "needs-answer", "billing@shop.x", now - 9 * 86_400);
            c.execute(
                "UPDATE threads SET notice_kind = 'receipt' WHERE gm_thrid = 7",
                [],
            )?;
            let ids: Vec<i64> = owed_replies(c, &me, now, 3)
                .unwrap()
                .iter()
                .map(|t| t.gm_thrid)
                .collect();
            assert_eq!(ids, vec![1, 2]);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn sync_state_reads_the_backfill_key() {
        assert_eq!(SyncState::parse(None), SyncState::Ready);
        assert_eq!(SyncState::parse(Some("junk")), SyncState::Ready);
        assert_eq!(
            SyncState::parse(Some(r#"{"done":true,"stored":9}"#)),
            SyncState::Ready
        );
        assert_eq!(
            SyncState::parse(Some(r#"{"done":false,"stored":0}"#)),
            SyncState::First
        );
        assert_eq!(
            SyncState::parse(Some(r#"{"done":false,"stored":1240}"#)),
            SyncState::Syncing(1240)
        );
    }

    #[test]
    fn sync_state_follows_the_worker_marker() {
        use crate::imap::sync::{Backfill, write_backfill};
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            assert_eq!(sync_state(c)?, SyncState::Ready);
            write_backfill(
                c,
                Backfill {
                    done: false,
                    stored: 0,
                },
            )?;
            assert_eq!(sync_state(c)?, SyncState::First);
            write_backfill(
                c,
                Backfill {
                    done: false,
                    stored: 1240,
                },
            )?;
            assert_eq!(sync_state(c)?, SyncState::Syncing(1240));
            write_backfill(
                c,
                Backfill {
                    done: true,
                    stored: 5000,
                },
            )?;
            assert_eq!(sync_state(c)?, SyncState::Ready);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn queries_use_indexes() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            for col in ["remind_at", "snoozed_until"] {
                let sql = format!(
                    "EXPLAIN QUERY PLAN SELECT t.gm_thrid FROM threads t WHERE t.{col} IS NOT NULL AND t.{col} >= 1 AND t.{col} < 2 AND t.trashed_at IS NULL"
                );
                let plan: Vec<String> = c.prepare(&sql).unwrap().query_map([], |r| r.get::<_, String>(3)).unwrap().map(Result::unwrap).collect();
                assert!(plan.iter().all(|p| !p.contains("SCAN threads")), "{plan:?}");
            }
            let plan: Vec<String> = c.prepare("EXPLAIN QUERY PLAN SELECT t.gm_thrid FROM threads t INDEXED BY idx_threads_container_date WHERE t.container='waiting' AND t.last_message_at < 5 AND t.trashed_at IS NULL ORDER BY t.last_message_at ASC").unwrap().query_map([], |r| r.get::<_, String>(3)).unwrap().map(Result::unwrap).collect();
            assert!(plan.iter().all(|p| !p.contains("SCAN threads")), "{plan:?}");
            Ok(())
        })
        .unwrap();
    }
}
