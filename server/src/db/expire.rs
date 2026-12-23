//! Auto-archive of unread Feed / Records mail (zero plan F4): daily, threads older than N days
//! go to Done, logged as `via = expire`, mirrored to Gmail through `imap_queue`.

use rusqlite::{Connection, params};

use super::{Container, DbResult, imap_queue, now_unix, thread_state, triage_log, workflow};
use crate::workflow::smart::Effects;

const DAY: i64 = 86_400;

fn candidates(conn: &Connection, container: Container, cutoff: i64) -> DbResult<Vec<i64>> {
    let mut st = conn.prepare(
        "SELECT t.gm_thrid FROM threads t
         WHERE t.container = ?1 AND t.unread_count > 0 AND t.trashed_at IS NULL
           AND t.last_message_at < ?2 AND t.pinned = 0 AND t.snoozed_until IS NULL
           AND NOT EXISTS (SELECT 1 FROM messages m WHERE m.gm_thrid = t.gm_thrid AND m.flagged = 1)
           AND NOT EXISTS (SELECT 1 FROM thread_labels l WHERE l.gm_thrid = t.gm_thrid
                           AND (l.label = ?3 OR l.label LIKE 'Projects/%'))
         ORDER BY t.last_message_at",
    )?;
    let rows = st.query_map(
        params![container.as_str(), cutoff, thread_state::TODO_LABEL],
        |r| r.get(0),
    )?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Move unread Feed threads older than `feed_days` and Records (paper-trail) threads older than
/// `records_days` to Done (0 = off). Returns the moved thread ids. Run inside a transaction.
pub fn expire_feed(
    conn: &Connection,
    now: i64,
    feed_days: i64,
    records_days: i64,
    me: &[String],
) -> DbResult<Vec<i64>> {
    let mut moved = Vec::new();
    for (container, days) in [
        (Container::Feed, feed_days),
        (Container::PaperTrail, records_days),
    ] {
        if days <= 0 {
            continue;
        }
        let e = Effects {
            container: Some(Container::Done),
            ..Default::default()
        };
        for id in candidates(conn, container, now - days * DAY)? {
            triage_log::record(conn, id, "done", "expire", me, now)?;
            if let Some(a) = workflow::apply_effects(conn, id, &e)? {
                for op in a.ops {
                    imap_queue::push_gmail_op(conn, op, now_unix())?;
                }
            }
            moved.push(id);
        }
    }
    Ok(moved)
}
