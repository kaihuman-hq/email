//! An answered invite is handled: after accepted / tentative / declined the thread moves to
//! Done (plain move, no implicit rule, Gmail mirror through `imap_queue`). `remove` never
//! moves; the caller decides. Undo = a plain move back to the previous container.

use rusqlite::Connection;

use crate::db::{Container, DbResult};
use crate::web::AppState;
use crate::web::api::model::Moved;
use crate::web::move_routes::{Always, move_thread_core};

/// Whether a thread in `prev` moves: everything but Done.
pub fn moves_from(prev: Container) -> bool {
    prev != Container::Done
}

/// The `moved` value of an answer.
pub fn moved(from: Option<Container>) -> Option<Moved> {
    from.map(|from| Moved {
        from,
        to: Container::Done,
    })
}

/// Move the thread to Done after an answer. `Some(previous container)` when it moved, `None`
/// when it was already Done, is unknown or the move failed (the answer itself stands).
pub async fn after_answer(s: &AppState, thrid: i64) -> Option<Container> {
    let prev =
        s.db.call(move |c| {
            Ok(crate::db::threads::get_thread(c, thrid)?
                .and_then(|t| t.container.parse::<Container>().ok()))
        })
        .await
        .ok()
        .flatten()?;
    if !moves_from(prev) {
        return None;
    }
    match move_thread_core(s, thrid, Container::Done, Always::No, "key").await {
        Ok((m, _)) => Some(m.previous).filter(|p| moves_from(*p)),
        Err(e) => {
            tracing::warn!(thrid, "rsvp: move to Done failed: {e:?}");
            None
        }
    }
}

/// Thread of the newest stored invite with this UID (calendar answers name events, not mail).
pub fn thread_of_uid(c: &Connection, uid: &str) -> DbResult<Option<i64>> {
    if uid.is_empty() {
        return Ok(None);
    }
    let mut st = c.prepare_cached(
        "SELECT m.gm_thrid, i.ics FROM message_ics i JOIN messages m ON m.gm_msgid = i.gm_msgid
         WHERE instr(i.ics, ?1) > 0 ORDER BY m.received_at DESC, m.id DESC",
    )?;
    let rows = st
        .query_map([uid], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows
        .into_iter()
        .find(|(_, text)| crate::ics::parse(text).is_some_and(|i| i.uid == uid))
        .map(|(t, _)| t))
}

/// `HX-Trigger` value for the reader card:
/// `{"rsvp-moved":{"thrid":"..","from":"..","answer":".."}}` (thrid as a string: Gmail ids pass
/// 2^53).
pub fn hx_trigger(thrid: i64, from: Container, answer: &str) -> String {
    serde_json::json!({"rsvp-moved": {"thrid": thrid.to_string(), "from": from.as_str(), "answer": answer}})
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn done_never_moves_others_do() {
        assert!(!moves_from(Container::Done));
        for c in Container::ALL.into_iter().filter(|c| *c != Container::Done) {
            assert!(moves_from(c), "{c:?}");
        }
    }

    #[test]
    fn moved_json() {
        assert_eq!(
            serde_json::to_value(moved(Some(Container::NeedsAnswer))).unwrap(),
            serde_json::json!({"from": "needs-answer", "to": "done"})
        );
        assert_eq!(
            serde_json::to_value(moved(None)).unwrap(),
            serde_json::Value::Null
        );
    }

    #[test]
    fn trigger_names_thread_and_origin() {
        let v: serde_json::Value = serde_json::from_str(&hx_trigger(
            1_700_000_000_000_000_001,
            Container::Feed,
            "declined",
        ))
        .unwrap();
        assert_eq!(v["rsvp-moved"]["thrid"], "1700000000000000001");
        assert_eq!(v["rsvp-moved"]["from"], "feed");
        assert_eq!(v["rsvp-moved"]["answer"], "declined");
    }

    #[test]
    fn thread_of_uid_parses_the_match() {
        let db = crate::db::Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let m = crate::db::threads::NewMessage {
                gm_msgid: 5,
                gm_thrid: 50,
                imap_uid: 5,
                received_at: 1,
                has_ics: true,
                ..Default::default()
            };
            crate::db::threads::upsert_message(c, &m, Container::NeedsAnswer)?;
            crate::ics::store(
                c,
                5,
                "BEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\nUID:u-1@x\r\n\
DTSTART:20261215T100000Z\r\nSUMMARY:S\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
            )?;
            assert_eq!(thread_of_uid(c, "u-1@x")?, Some(50));
            assert_eq!(thread_of_uid(c, "u-1")?, None, "substring is not the uid");
            assert_eq!(thread_of_uid(c, "")?, None);
            Ok(())
        })
        .unwrap();
    }
}
