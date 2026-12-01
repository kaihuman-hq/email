//! Thread state: snooze, follow-up reminders, mute, set aside (docs/workflow-api.md).
//!
//! Plain sync functions over a `&Connection`. Each mutation changes SQLite first and returns
//! the [`GmailOp`]s that mirror it (the caller queues them), like `db::workflow`.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::threads::{self, THREAD_COLS, ThreadRow};
use super::workflow::{self as wf, GmailOp};
use super::{Container, DbResult};
use crate::workflow::smart::Effects;

/// Gmail user label carried by snoozed threads.
pub const SNOOZED_LABEL: &str = "Snoozed";

/// Per-thread state (the columns added by migration 006).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ThreadState {
    pub snoozed_until: Option<i64>,
    /// Container a snoozed thread returns to.
    pub snooze_prev: Option<String>,
}

pub fn get(conn: &Connection, gm_thrid: i64) -> DbResult<Option<ThreadState>> {
    Ok(conn
        .query_row(
            "SELECT snoozed_until, snooze_prev FROM threads WHERE gm_thrid = ?1",
            [gm_thrid],
            |r| {
                Ok(ThreadState {
                    snoozed_until: r.get(0)?,
                    snooze_prev: r.get(1)?,
                })
            },
        )
        .optional()?)
}

/// Result of [`on_new_message`]: Gmail ops plus a container the caller must adopt.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewMessageOutcome {
    pub ops: Vec<GmailOp>,
    pub container: Option<Container>,
    pub container_changed: bool,
}

fn effects(conn: &Connection, gm_thrid: i64, e: &Effects) -> DbResult<wf::Applied> {
    Ok(wf::apply_effects(conn, gm_thrid, e)?.unwrap_or_default())
}

// ---- snooze -------------------------------------------------------------------

/// Snooze until `until` (unix seconds): remember the container, move to `done` and add the
/// `Snoozed` label. `None` when the thread does not exist.
pub fn snooze(conn: &Connection, gm_thrid: i64, until: i64) -> DbResult<Option<Vec<GmailOp>>> {
    let Some(t) = threads::get_thread(conn, gm_thrid)? else {
        return Ok(None);
    };
    let st = get(conn, gm_thrid)?.unwrap_or_default();
    // Snoozing again keeps the original destination.
    let prev = match (st.snoozed_until, st.snooze_prev) {
        (Some(_), Some(p)) => p,
        _ if t.container == Container::Done.as_str() => Container::NeedsAnswer.as_str().into(),
        _ => t.container,
    };
    conn.execute(
        "UPDATE threads SET snoozed_until = ?2, snooze_prev = ?3 WHERE gm_thrid = ?1",
        params![gm_thrid, until, prev],
    )?;
    let eff = Effects {
        container: Some(Container::Done),
        add_labels: vec![SNOOZED_LABEL.into()],
        ..Effects::default()
    };
    Ok(Some(effects(conn, gm_thrid, &eff)?.ops))
}

/// End a snooze: clear the state, drop the label, move back to `snooze_prev` (only while the
/// thread is still in `done`). `timer` = the wake time came: also flag it "needs you".
/// A thread that is not snoozed yields no ops.
pub fn wake(conn: &Connection, gm_thrid: i64, timer: bool) -> DbResult<Option<Vec<GmailOp>>> {
    let Some(t) = threads::get_thread(conn, gm_thrid)? else {
        return Ok(None);
    };
    let st = get(conn, gm_thrid)?.unwrap_or_default();
    if st.snoozed_until.is_none() {
        return Ok(Some(Vec::new()));
    }
    conn.execute(
        "UPDATE threads SET snoozed_until = NULL, snooze_prev = NULL WHERE gm_thrid = ?1",
        [gm_thrid],
    )?;
    let back = (t.container == Container::Done.as_str())
        .then(|| st.snooze_prev.and_then(|p| p.parse::<Container>().ok()))
        .flatten();
    let eff = Effects {
        container: back,
        remove_labels: vec![SNOOZED_LABEL.into()],
        needs_action: timer.then_some(true),
        ..Effects::default()
    };
    Ok(Some(effects(conn, gm_thrid, &eff)?.ops))
}

/// Threads whose snooze ended.
pub fn due_snoozes(conn: &Connection, now: i64) -> DbResult<Vec<i64>> {
    let mut stmt = conn.prepare_cached(
        "SELECT gm_thrid FROM threads WHERE snoozed_until IS NOT NULL AND snoozed_until <= ?1
         ORDER BY snoozed_until",
    )?;
    let rows = stmt.query_map([now], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Snoozed threads, soonest wake first.
pub fn snoozed_threads(conn: &Connection, limit: i64) -> DbResult<Vec<ThreadRow>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {THREAD_COLS} FROM threads t WHERE t.snoozed_until IS NOT NULL
         ORDER BY t.snoozed_until, t.gm_thrid LIMIT ?1"
    ))?;
    let rows = stmt.query_map([limit], ThreadRow::from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

// ---- ingest hook ------------------------------------------------------------------

/// A message of the thread was just ingested (live mail only). Mail from someone else ends a
/// snooze (the normal triage already reopened the thread).
pub fn on_new_message(conn: &Connection, gm_thrid: i64, own: bool) -> DbResult<NewMessageOutcome> {
    let mut out = NewMessageOutcome::default();
    if own {
        return Ok(out);
    }
    let st = get(conn, gm_thrid)?.unwrap_or_default();
    if st.snoozed_until.is_some() {
        conn.execute(
            "UPDATE threads SET snoozed_until = NULL, snooze_prev = NULL WHERE gm_thrid = ?1",
            [gm_thrid],
        )?;
        let eff = Effects {
            remove_labels: vec![SNOOZED_LABEL.into()],
            ..Effects::default()
        };
        out.ops.extend(effects(conn, gm_thrid, &eff)?.ops);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use crate::db::threads::{NewMessage, upsert_message};

    fn add(c: &mut Connection, msgid: i64, thrid: i64, from: &str, cont: Container) {
        let m = NewMessage {
            gm_msgid: msgid,
            gm_thrid: thrid,
            imap_uid: msgid as u32,
            message_id_header: format!("<m{msgid}@x>"),
            from_addr: from.into(),
            subject: format!("subject {msgid}"),
            body_text: "hello".into(),
            received_at: 1_700_000_000 + msgid,
            ..Default::default()
        };
        upsert_message(c, &m, cont).unwrap();
    }

    fn container(c: &Connection, thrid: i64) -> String {
        threads::get_thread(c, thrid).unwrap().unwrap().container
    }

    fn has_label(c: &Connection, thrid: i64, l: &str) -> bool {
        wf::thread_labels(c, thrid).unwrap().iter().any(|x| x == l)
    }

    fn needs(c: &Connection, thrid: i64) -> bool {
        wf::thread_info(c, thrid).unwrap().unwrap().needs_action
    }

    #[test]
    fn snooze_moves_to_done_and_labels() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            add(c, 1, 10, "a@x.com", Container::Waiting);
            let ops = snooze(c, 10, 5_000)?.unwrap();
            assert_eq!(container(c, 10), "done");
            assert!(has_label(c, 10, SNOOZED_LABEL));
            let st = get(c, 10)?.unwrap();
            assert_eq!(st.snoozed_until, Some(5_000));
            assert_eq!(st.snooze_prev.as_deref(), Some("waiting"));
            // Label op and container move (drops \Inbox / c/*).
            assert!(ops.iter().any(|o| matches!(o, GmailOp::Labels { add, .. }
                if add.contains(&SNOOZED_LABEL.to_string()))));
            assert!(
                ops.iter()
                    .any(|o| matches!(o, GmailOp::Labels { remove, .. }
                if remove.iter().any(|l| l == "\\Inbox")))
            );
            assert!(snooze(c, 99, 5_000)?.is_none());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn snooze_from_done_returns_to_needs_answer() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            add(c, 1, 10, "a@x.com", Container::Done);
            snooze(c, 10, 5_000)?;
            assert_eq!(
                get(c, 10)?.unwrap().snooze_prev.as_deref(),
                Some("needs-answer")
            );
            // Re-snoozing keeps the first destination.
            add(c, 2, 11, "a@x.com", Container::Feed);
            snooze(c, 11, 5_000)?;
            snooze(c, 11, 9_000)?;
            let st = get(c, 11)?.unwrap();
            assert_eq!(
                (st.snoozed_until, st.snooze_prev.as_deref()),
                (Some(9_000), Some("feed"))
            );
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn timer_wake_restores_and_flags() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            add(c, 1, 10, "a@x.com", Container::Feed);
            snooze(c, 10, 5_000)?;
            assert!(due_snoozes(c, 4_999)?.is_empty());
            assert_eq!(due_snoozes(c, 5_000)?, vec![10]);
            wake(c, 10, true)?.unwrap();
            assert_eq!(container(c, 10), "feed");
            assert!(!has_label(c, 10, SNOOZED_LABEL));
            assert!(needs(c, 10));
            assert_eq!(get(c, 10)?.unwrap(), ThreadState::default());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn manual_unsnooze_does_not_flag_and_respects_moves() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            add(c, 1, 10, "a@x.com", Container::Feed);
            snooze(c, 10, 5_000)?;
            wake(c, 10, false)?.unwrap();
            assert_eq!(container(c, 10), "feed");
            assert!(!needs(c, 10));
            // Moved away from done meanwhile: stays where the user put it.
            add(c, 2, 11, "a@x.com", Container::Feed);
            snooze(c, 11, 5_000)?;
            threads::set_container(c, 11, Container::Waiting)?;
            wake(c, 11, true)?;
            assert_eq!(container(c, 11), "waiting");
            // Not snoozed: nothing to do.
            assert!(wake(c, 11, false)?.unwrap().is_empty());
            assert!(wake(c, 99, false)?.is_none());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn snoozed_list_orders_by_wake_time() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            add(c, 1, 10, "a@x.com", Container::Feed);
            add(c, 2, 11, "a@x.com", Container::Feed);
            add(c, 3, 12, "a@x.com", Container::Feed);
            snooze(c, 10, 9_000)?;
            snooze(c, 11, 3_000)?;
            let ids: Vec<i64> = snoozed_threads(c, 10)?.iter().map(|t| t.gm_thrid).collect();
            assert_eq!(ids, vec![11, 10]);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn new_foreign_message_ends_snooze() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            add(c, 1, 10, "a@x.com", Container::Feed);
            snooze(c, 10, 5_000)?;
            assert!(on_new_message(c, 10, true)?.ops.is_empty());
            assert!(get(c, 10)?.unwrap().snoozed_until.is_some());
            let out = on_new_message(c, 10, false)?;
            assert!(!out.ops.is_empty());
            assert_eq!(get(c, 10)?.unwrap(), ThreadState::default());
            assert!(!has_label(c, 10, SNOOZED_LABEL));
            Ok(())
        })
        .unwrap();
    }
}
