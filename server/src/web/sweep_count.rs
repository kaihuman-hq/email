//! Number of open Sweep batches for the sidebar entry and the Overview button.
//!
//! Building batches reads every candidate thread's messages and the rule hints, too much for a
//! sidebar that re-renders on every `mail-changed`. The count is cached per database behind a
//! cheap fingerprint of what decides the batches: the candidate threads (one indexed aggregate),
//! kept batches, delete-log growth (proposals) and the UTC day. A changed fingerprint or an entry
//! older than [`TTL`] rebuilds.

use std::sync::Mutex;

use rusqlite::Connection;

use crate::db::DbResult;
use crate::db::thread_state::TODO_LABEL;

/// Upper bound on a cached count's age (seconds).
const TTL: i64 = 300;

type Fingerprint = (i64, f64, f64, f64, f64, String, i64, i64);

struct Entry {
    conn: usize,
    print: Fingerprint,
    at: i64,
    count: i64,
}

static CACHE: Mutex<Option<Entry>> = Mutex::new(None);

fn fingerprint(c: &Connection, now: i64) -> DbResult<Fingerprint> {
    let (n, at, unread, mix, groups): (i64, f64, f64, f64, f64) = c.query_row(
        "SELECT count(*), total(t.last_message_at), total(t.unread_count),
                total((CASE t.container WHEN 'needs-answer' THEN 1 WHEN 'feed' THEN 2 ELSE 3 END)
                      * (t.gm_thrid % 1000003)),
                total(length(coalesce(t.group_key, '')) + length(coalesce(t.notice_kind, '')))
         FROM threads t
         WHERE t.trashed_at IS NULL AND t.pinned = 0 AND t.snoozed_until IS NULL
           AND (t.container IN ('needs-answer', 'feed', 'paper-trail')
                OR t.gm_thrid IN (SELECT gm_thrid FROM thread_labels WHERE label = ?1))",
        [TODO_LABEL],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    )?;
    let keeps: String = c.query_row(
        "SELECT count(*) || ':' || coalesce(group_concat(value, ','), '')
         FROM app_kv WHERE key LIKE 'sweep_keep:%'",
        [],
        |r| r.get(0),
    )?;
    let deletes: i64 = c.query_row("SELECT coalesce(max(rowid), 0) FROM delete_log", [], |r| {
        r.get(0)
    })?;
    Ok((
        n,
        at,
        unread,
        mix,
        groups,
        keeps,
        deletes,
        now.div_euclid(86_400),
    ))
}

/// Open Sweep batches (the ones `GET /sweep` shows), cached.
pub fn open_batches(c: &Connection, now: i64, me: &[String]) -> DbResult<i64> {
    let key = std::ptr::from_ref(c) as usize;
    let print = fingerprint(c, now)?;
    if let Ok(g) = CACHE.lock()
        && let Some(e) = g.as_ref()
        && e.conn == key
        && e.print == print
        && now - e.at < TTL
    {
        return Ok(e.count);
    }
    let count = crate::zero::sweep::batches(c, now, me)?.batches.len() as i64;
    if let Ok(mut g) = CACHE.lock() {
        *g = Some(Entry {
            conn: key,
            print,
            at: now,
            count,
        });
    }
    Ok(count)
}
