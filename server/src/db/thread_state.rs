//! Thread state: snooze, follow-up reminders, mute, set aside (docs/workflow-api.md).
//!
//! Plain sync functions over a `&Connection`. Each mutation changes SQLite first and returns
//! the [`GmailOp`]s that mirror it (the caller queues them), like `db::workflow`.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::threads::{self, THREAD_COLS, ThreadRow};
use super::workflow::{self as wf, GmailOp};
use super::{Container, DbResult};
use crate::config::Config;
use crate::workflow::smart::Effects;

/// Gmail user label carried by snoozed threads.
pub const SNOOZED_LABEL: &str = "Snoozed";
/// Gmail user label carried by muted threads.
pub const MUTED_LABEL: &str = "Muted";

/// Gmail user label carried by to-dos (docs/plans/v14-d-todos.md).
pub const TODO_LABEL: &str = "To do";

/// Labels the app manages itself (To do, Snoozed, Muted, the Dev view's label, container
/// labels `c`, `c/*`): they have their own view, so the sidebar's Labels list hides them.
pub fn is_app_label(name: &str, dev_label: &str) -> bool {
    [TODO_LABEL, SNOOZED_LABEL, MUTED_LABEL]
        .iter()
        .chain(std::iter::once(&dev_label))
        .any(|l| !l.is_empty() && name.eq_ignore_ascii_case(l))
        || name == "c"
        || name.starts_with("c/")
        || crate::workflow::delete_after::is_schedule_label(name)
}

// ---- own mail (X7) ------------------------------------------------------------------

/// Gmail's system label on mail I sent (`X-GM-LABELS`).
pub const SENT_LABEL: &str = "\\Sent";

/// Proof that a message with one of my addresses in `From` was really sent by me:
/// Gmail's `\Sent` label, or its Message-ID is in the outbox (sent from here). A bare
/// own `From` proves nothing; anyone can write it.
pub fn sent_by_me(conn: &Connection, labels: &[String], message_id: &str) -> DbResult<bool> {
    if labels.iter().any(|l| l.eq_ignore_ascii_case(SENT_LABEL)) {
        return Ok(true);
    }
    let id = message_id.trim();
    if id.is_empty() {
        return Ok(false);
    }
    Ok(conn
        .query_row(
            "SELECT 1 FROM outbox WHERE json_extract(payload_json, '$.message_id') = ?1 LIMIT 1",
            [id],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// `gm_msgid`s of `msgs` that are from one of my addresses (`me`) with proof
/// ([`sent_by_me`]): the messages to show as "You".
pub fn sent_ids(
    conn: &Connection,
    me: &[String],
    msgs: &[threads::MessageRow],
) -> DbResult<Vec<i64>> {
    let mut out = Vec::new();
    for m in msgs {
        if me.iter().any(|a| a.eq_ignore_ascii_case(&m.from_addr))
            && sent_by_me(conn, &m.labels, &m.message_id_header)?
        {
            out.push(m.gm_msgid);
        }
    }
    Ok(out)
}

/// Per-thread state (the columns added by migration 007).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ThreadState {
    pub snoozed_until: Option<i64>,
    /// Container a snoozed thread returns to.
    pub snooze_prev: Option<String>,
    /// Follow-up reminder time and when it was set.
    pub remind_at: Option<i64>,
    pub remind_set_at: Option<i64>,
    pub muted: bool,
    /// Set aside (pinned).
    pub pinned: bool,
    /// Carries the `To do` label.
    pub todo: bool,
    /// Container a to-do returns to when completed.
    pub todo_prev: Option<String>,
}

pub fn get(conn: &Connection, gm_thrid: i64) -> DbResult<Option<ThreadState>> {
    Ok(conn
        .query_row(
            "SELECT snoozed_until, snooze_prev, remind_at, remind_set_at, muted, pinned,
                    EXISTS(SELECT 1 FROM thread_labels l WHERE l.gm_thrid = threads.gm_thrid
                           AND l.label = ?2), todo_prev
             FROM threads WHERE gm_thrid = ?1",
            params![gm_thrid, TODO_LABEL],
            |r| {
                Ok(ThreadState {
                    snoozed_until: r.get(0)?,
                    snooze_prev: r.get(1)?,
                    remind_at: r.get(2)?,
                    remind_set_at: r.get(3)?,
                    muted: r.get(4)?,
                    pinned: r.get(5)?,
                    todo: r.get(6)?,
                    todo_prev: r.get(7)?,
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
        needs_action: (timer && back.is_some()).then_some(true),
        container: back,
        remove_labels: vec![SNOOZED_LABEL.into()],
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

// ---- follow-up reminder -----------------------------------------------------------

/// Set the reminder to fire at `at` (unix seconds; `0` clears it). `false` = no such thread.
pub fn set_reminder(conn: &Connection, gm_thrid: i64, at: i64, now: i64) -> DbResult<bool> {
    let (at, set_at) = if at == 0 {
        (None, None)
    } else {
        (Some(at), Some(now))
    };
    Ok(conn.execute(
        "UPDATE threads SET remind_at = ?2, remind_set_at = ?3 WHERE gm_thrid = ?1",
        params![gm_thrid, at, set_at],
    )? > 0)
}

/// Threads whose reminder is due.
pub fn due_reminders(conn: &Connection, now: i64) -> DbResult<Vec<i64>> {
    let mut stmt = conn.prepare_cached(
        "SELECT gm_thrid FROM threads WHERE remind_at IS NOT NULL AND remind_at <= ?1
         ORDER BY remind_at",
    )?;
    let rows = stmt.query_map([now], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// A reminder came due: when nobody else wrote since it was set, bring the thread back to
/// `needs-answer` flagged "needs you". Always clears the reminder. `Some(ops)` = it fired.
pub fn fire_reminder(
    conn: &Connection,
    cfg: &Config,
    gm_thrid: i64,
) -> DbResult<Option<Vec<GmailOp>>> {
    let st = get(conn, gm_thrid)?.unwrap_or_default();
    let Some(set_at) = st.remind_set_at.filter(|_| st.remind_at.is_some()) else {
        return Ok(None);
    };
    conn.execute(
        "UPDATE threads SET remind_at = NULL, remind_set_at = NULL WHERE gm_thrid = ?1",
        [gm_thrid],
    )?;
    let mut stmt = conn.prepare_cached(
        "SELECT from_addr FROM messages WHERE gm_thrid = ?1 AND received_at > ?2",
    )?;
    let replied = stmt
        .query_map(params![gm_thrid, set_at], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?
        .iter()
        .any(|a| !cfg.is_own_address(a));
    if replied {
        return Ok(None);
    }
    // A snoozed thread wakes first, so it is not in both lists.
    let mut ops = wake(conn, gm_thrid, false)?.unwrap_or_default();
    let eff = Effects {
        container: Some(Container::NeedsAnswer),
        needs_action: Some(true),
        ..Effects::default()
    };
    ops.extend(effects(conn, gm_thrid, &eff)?.ops);
    Ok(Some(ops))
}

// ---- mute ---------------------------------------------------------------------------

/// Mute / unmute. Muting adds the `Muted` label and archives the thread, marked read; from
/// then on mail from others is archived on arrival ([`on_new_message`]). `None` = no thread.
pub fn set_muted(conn: &Connection, gm_thrid: i64, on: bool) -> DbResult<Option<Vec<GmailOp>>> {
    if threads::get_thread(conn, gm_thrid)?.is_none() {
        return Ok(None);
    }
    conn.execute(
        "UPDATE threads SET muted = ?2 WHERE gm_thrid = ?1",
        params![gm_thrid, on],
    )?;
    let eff = if on {
        Effects {
            container: Some(Container::Done),
            add_labels: vec![MUTED_LABEL.into()],
            mark_read: true,
            needs_action: Some(false),
            ..Effects::default()
        }
    } else {
        Effects {
            remove_labels: vec![MUTED_LABEL.into()],
            ..Effects::default()
        }
    };
    Ok(Some(effects(conn, gm_thrid, &eff)?.ops))
}

// ---- set aside ----------------------------------------------------------------------

/// Set aside / put back. Mirrors Gmail's star on the newest message (`\Flagged`).
/// `None` = no such thread.
pub fn set_pinned(conn: &Connection, gm_thrid: i64, on: bool) -> DbResult<Option<Vec<GmailOp>>> {
    if threads::get_thread(conn, gm_thrid)?.is_none() {
        return Ok(None);
    }
    conn.execute(
        "UPDATE threads SET pinned = ?2 WHERE gm_thrid = ?1",
        params![gm_thrid, on],
    )?;
    let flag = vec!["\\Flagged".to_string()];
    let (add, remove) = if on { (flag, vec![]) } else { (vec![], flag) };
    // Set: the newest message. Clear: every message (an older one may carry the star too).
    let uids = if on {
        threads::latest_message(conn, gm_thrid)?
            .map(|m| vec![m.imap_uid])
            .unwrap_or_default()
    } else {
        threads::thread_uids(conn, gm_thrid)?
    };
    // Mirror the star locally on exactly those messages, so a Gmail star change on another
    // message of the thread arriving before the STORE succeeds recomputes the same pin.
    for u in &uids {
        conn.execute(
            "UPDATE messages SET flagged = ?3 WHERE gm_thrid = ?1 AND imap_uid = ?2",
            params![gm_thrid, u, on],
        )?;
    }
    Ok(Some(if uids.is_empty() {
        Vec::new()
    } else {
        vec![GmailOp::Flags { uids, add, remove }]
    }))
}

/// Set-aside threads of every container, newest first.
pub fn pinned_threads(conn: &Connection, limit: i64) -> DbResult<Vec<ThreadRow>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {THREAD_COLS} FROM threads t WHERE t.pinned = 1
         ORDER BY t.last_message_at DESC, t.gm_thrid DESC LIMIT ?1"
    ))?;
    let rows = stmt.query_map([limit], ThreadRow::from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

// ---- to do ----------------------------------------------------------------------------

fn todo_prev(conn: &Connection, gm_thrid: i64) -> DbResult<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT todo_prev FROM threads WHERE gm_thrid = ?1",
            [gm_thrid],
            |r| r.get(0),
        )
        .optional()?
        .flatten())
}

/// Mark / put back a to-do. Marking remembers the container (`done` -> `needs-answer`), moves
/// the thread to `done` and adds the `To do` label. Putting back removes the label and returns
/// to the remembered container, only while the thread is still in `done`. `None` = no thread.
/// `prev` (turning on only) is the container to remember instead of the current one, e.g. when
/// undoing a completion; an already marked to-do keeps its own.
pub fn set_todo(
    conn: &Connection,
    gm_thrid: i64,
    on: bool,
    prev: Option<&str>,
) -> DbResult<Option<Vec<GmailOp>>> {
    let Some(t) = threads::get_thread(conn, gm_thrid)? else {
        return Ok(None);
    };
    let st = get(conn, gm_thrid)?.unwrap_or_default();
    let prev_arg = prev;
    let prev = todo_prev(conn, gm_thrid)?;
    let eff = if on {
        // Already a to-do keeps its original destination.
        let keep = prev.filter(|_| st.todo);
        let given = prev_arg.filter(|p| p.parse::<Container>().is_ok_and(|c| c != Container::Done));
        let prev = keep.or_else(|| given.map(String::from)).unwrap_or_else(|| {
            if t.container == Container::Done.as_str() {
                Container::NeedsAnswer.as_str().into()
            } else {
                t.container.clone()
            }
        });
        conn.execute(
            "UPDATE threads SET todo_prev = ?2 WHERE gm_thrid = ?1",
            params![gm_thrid, prev],
        )?;
        Effects {
            container: Some(Container::Done),
            add_labels: vec![TODO_LABEL.into()],
            ..Effects::default()
        }
    } else {
        conn.execute(
            "UPDATE threads SET todo_prev = NULL WHERE gm_thrid = ?1",
            [gm_thrid],
        )?;
        let back = (t.container == Container::Done.as_str())
            .then(|| prev.and_then(|p| p.parse::<Container>().ok()))
            .flatten();
        Effects {
            container: back,
            remove_labels: vec![TODO_LABEL.into()],
            ..Effects::default()
        }
    };
    Ok(Some(effects(conn, gm_thrid, &eff)?.ops))
}

/// A to-do is moved explicitly: drop the label and the remembered container. No ops when the
/// thread is not a to-do.
pub fn clear_todo_for_move(conn: &Connection, gm_thrid: i64) -> DbResult<Vec<GmailOp>> {
    if !get(conn, gm_thrid)?.is_some_and(|s| s.todo) {
        return Ok(Vec::new());
    }
    conn.execute(
        "UPDATE threads SET todo_prev = NULL WHERE gm_thrid = ?1",
        [gm_thrid],
    )?;
    let eff = Effects {
        remove_labels: vec![TODO_LABEL.into()],
        ..Effects::default()
    };
    Ok(effects(conn, gm_thrid, &eff)?.ops)
}

const TODO_WHERE: &str = "t.gm_thrid IN (SELECT gm_thrid FROM thread_labels WHERE label = ?1)
     AND t.trashed_at IS NULL";

/// To-dos (not trashed), newest first.
pub fn todo_threads(conn: &Connection, limit: i64) -> DbResult<Vec<ThreadRow>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {THREAD_COLS} FROM threads t WHERE {TODO_WHERE}
         ORDER BY t.last_message_at DESC, t.gm_thrid DESC LIMIT ?2"
    ))?;
    let rows = stmt.query_map(params![TODO_LABEL, limit], ThreadRow::from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// (all to-dos, to-dos with unread mail).
pub fn todo_counts(conn: &Connection) -> DbResult<(i64, i64)> {
    Ok(conn.query_row(
        &format!(
            "SELECT COUNT(*), COALESCE(SUM(t.unread_count > 0), 0) FROM threads t WHERE {TODO_WHERE}"
        ),
        [TODO_LABEL],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?)
}

// ---- ingest hook ------------------------------------------------------------------

/// A message of the thread was just ingested (live mail only). Mail from someone else ends a
/// snooze when triage left the thread outside `done` (blocked sender / archiving rule: the
/// snooze stays and still wakes). Reads the thread's container after triage.
pub fn on_new_message(conn: &Connection, gm_thrid: i64, own: bool) -> DbResult<NewMessageOutcome> {
    let mut out = NewMessageOutcome::default();
    if own {
        return Ok(out);
    }
    let st = get(conn, gm_thrid)?.unwrap_or_default();
    if st.remind_at.is_some() {
        set_reminder(conn, gm_thrid, 0, 0)?; // a reply arrived
    }
    let still_done = threads::get_thread(conn, gm_thrid)?
        .is_some_and(|t| t.container == Container::Done.as_str());
    if st.snoozed_until.is_some() && !still_done {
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
    if st.muted {
        let eff = Effects {
            container: Some(Container::Done),
            mark_read: true,
            needs_action: Some(false),
            ..Effects::default()
        };
        let a = effects(conn, gm_thrid, &eff)?;
        out.ops.extend(a.ops);
        out.container = Some(Container::Done);
        out.container_changed = a.container_changed;
    }
    if st.todo {
        // Stays a to-do: back to done if triage moved it out; unread, needs_action untouched.
        let in_done = threads::get_thread(conn, gm_thrid)?
            .is_some_and(|t| t.container == Container::Done.as_str());
        if !in_done {
            let eff = Effects {
                container: Some(Container::Done),
                ..Effects::default()
            };
            let a = effects(conn, gm_thrid, &eff)?;
            out.ops.extend(a.ops);
            out.container = Some(Container::Done);
            out.container_changed = out.container_changed || a.container_changed;
        }
    }
    Ok(out)
}

// ---- v20 WP-D: paging and Parked counts ----------------------------------------------

use super::filters::ListFilter;
use super::keyset::Cursor;
use rusqlite::params_from_iter;
use rusqlite::types::Value;
use std::collections::HashSet;

fn keyed(conn: &Connection, ids: &[i64]) -> DbResult<std::collections::HashMap<i64, String>> {
    let json = serde_json::to_string(ids).unwrap_or_else(|_| "[]".into());
    let mut stmt = conn.prepare_cached(
        "SELECT gm_thrid, group_key FROM threads
         WHERE gm_thrid IN (SELECT value FROM json_each(?1)) AND group_key IS NOT NULL",
    )?;
    let rows = stmt.query_map([json], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// One page of a container list (`limit` rows from `offset`, newest first) that never splits a
/// stack: a stack belongs to the page of its newest thread, so rows whose stack key already
/// showed up on an earlier page are left out and the older members of a stack that starts on
/// this page are pulled in (they follow the window). Returns the rows in list order.
pub fn container_page(
    conn: &Connection,
    container: Container,
    f: &ListFilter,
    limit: i64,
    offset: i64,
) -> DbResult<Vec<ThreadRow>> {
    Ok(container_page_at(conn, container, f, limit, offset, None, None)?.rows)
}

/// A page of [`container_page_at`]: rows in list order, whether more follow and the keyset
/// cursor of the window's last raw row (the next page starts after it).
pub struct ContainerPage {
    pub rows: Vec<ThreadRow>,
    pub more: bool,
    pub next: Option<Cursor>,
    /// Highest `messages.id` the page was read at; the tail URL carries it (`asof=`).
    pub asof: i64,
}

/// [`container_page`] from an offset or (fix WP-1) after a keyset cursor: "earlier pages" are
/// then every thread at or before the cursor in list order, so own removals and new mail never
/// shift the window.
///
/// `asof` (fix2 keys) = the highest `messages.id` when the first page was read. A tail replays
/// the stacks that page showed: a thread counts for the cursor side by its newest message with
/// `id <= asof`, so mail that arrived since (a new thread, or new mail on an old member) does not
/// make a stack look "already shown" while its older members were never paged in. `None` = now.
pub fn container_page_at(
    conn: &Connection,
    container: Container,
    f: &ListFilter,
    limit: i64,
    offset: i64,
    after: Option<Cursor>,
    asof: Option<i64>,
) -> DbResult<ContainerPage> {
    let asof = match asof {
        Some(a) => a,
        None => conn.query_row("SELECT COALESCE(MAX(id), 0) FROM messages", [], |r| {
            r.get(0)
        })?,
    };
    let mut window = threads::list_container_at(conn, container, f, limit + 1, offset, after)?;
    let more = window.len() as i64 > limit;
    window.truncate(limit.max(0) as usize);
    let next = window.last().map(Cursor::of);
    let ids: Vec<i64> = window.iter().map(|t| t.gm_thrid).collect();
    let keys = keyed(conn, &ids)?;
    let mut earlier: HashSet<String> = match after {
        Some(cur) => {
            let (extra, vals) = f.sql("t", 5);
            let mut stmt = conn.prepare_cached(&format!(
                "SELECT DISTINCT t.group_key FROM threads t WHERE t.container = ?1
                 AND t.trashed_at IS NULL AND t.group_key IS NOT NULL
                 AND ((SELECT MAX(m.received_at) FROM messages m
                        WHERE m.gm_thrid = t.gm_thrid AND m.id <= ?4), t.gm_thrid) >= (?2, ?3){extra}"
            ))?;
            let mut p: Vec<Value> = vec![
                container.as_str().to_string().into(),
                cur.at.into(),
                cur.id.into(),
                asof.into(),
            ];
            p.extend(vals);
            stmt.query_map(params_from_iter(p), |r| r.get::<_, String>(0))?
                .collect::<Result<_, _>>()?
        }
        None => HashSet::new(),
    };
    if offset > 0 {
        let prev = threads::list_container_at(conn, container, f, offset, 0, after)?;
        let pids: Vec<i64> = prev.iter().map(|t| t.gm_thrid).collect();
        earlier.extend(keyed(conn, &pids)?.into_values());
    }
    let mut out: Vec<ThreadRow> = window
        .into_iter()
        .filter(|t| keys.get(&t.gm_thrid).is_none_or(|k| !earlier.contains(k)))
        .collect();
    let mine: Vec<&String> = out
        .iter()
        .filter_map(|t| keys.get(&t.gm_thrid))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    if !mine.is_empty() {
        let json = serde_json::to_string(&mine).unwrap_or_else(|_| "[]".into());
        let (extra, vals) = f.sql("t", 3);
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT {THREAD_COLS} FROM threads t WHERE t.container = ?1 AND t.trashed_at IS NULL
             AND t.group_key IN (SELECT value FROM json_each(?2)){extra}
             ORDER BY t.last_message_at DESC"
        ))?;
        let mut p: Vec<Value> = vec![container.as_str().to_string().into(), json.into()];
        p.extend(vals);
        let have: HashSet<i64> = ids.iter().copied().collect();
        let more = stmt.query_map(params_from_iter(p), ThreadRow::from_row)?;
        for t in more {
            let t = t?;
            if !have.contains(&t.gm_thrid) {
                out.push(t);
            }
        }
    }
    // Threads with mail newer than the first page's read belong to page 1 of the next refresh,
    // not to the end of a tail (they would show a stack's new head there).
    if after.is_some() && !out.is_empty() {
        let json = serde_json::to_string(&out.iter().map(|t| t.gm_thrid).collect::<Vec<_>>())
            .unwrap_or_else(|_| "[]".into());
        let mut stmt = conn.prepare_cached(
            "SELECT DISTINCT gm_thrid FROM messages
             WHERE id > ?1 AND gm_thrid IN (SELECT value FROM json_each(?2))",
        )?;
        let newer: HashSet<i64> = stmt
            .query_map(rusqlite::params![asof, json], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        // Only when the thread now sorts before the cursor (page 1 of the next refresh); an old
        // thread re-ingested with a new id but an old date still belongs in the tail.
        let cur_at = after.map_or(i64::MAX, |c| c.at);
        out.retain(|t| !(newer.contains(&t.gm_thrid) && t.last_message_at > cur_at));
    }
    Ok(ContainerPage {
        rows: out,
        more,
        next,
        asof,
    })
}

/// Sidebar "Parked": (set aside, snoozed, next snooze wake, scheduled sends, failed sends).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Parked {
    pub aside: i64,
    pub snoozed: i64,
    pub next_wake: Option<i64>,
    pub scheduled: i64,
    pub failed: i64,
    pub sync_problems: i64,
    /// Drafts written by an agent and not yet opened by the owner (sidebar entry when > 0).
    pub agent_drafts: i64,
}

pub fn parked_counts(conn: &Connection, now: i64) -> DbResult<Parked> {
    let (aside, snoozed, next_wake) = conn.query_row(
        "SELECT COALESCE(SUM(pinned = 1), 0), COALESCE(SUM(snoozed_until IS NOT NULL), 0),
                MIN(snoozed_until)
         FROM threads WHERE trashed_at IS NULL",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let scheduled = super::outbox::count_scheduled(conn, now)?;
    let failed = super::outbox::count_failed(conn)?;
    let sync_problems = super::imap_queue::count_problems(conn)?;
    let agent_drafts = super::agent_owner::count(conn)?;
    Ok(Parked {
        aside,
        snoozed,
        next_wake,
        scheduled,
        failed,
        sync_problems,
        agent_drafts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use crate::db::threads::{NewMessage, upsert_message};

    #[test]
    fn app_labels_are_hidden_from_the_sidebar() {
        for l in ["To do", "Snoozed", "Muted", "Dev", "dev", "c", "c/feed"] {
            assert!(is_app_label(l, "Dev"), "{l}");
        }
        assert!(is_app_label("Code", "Code") && !is_app_label("Dev", "Code"));
        for l in ["Work", "Receipts", "cat", "Dev/x"] {
            assert!(!is_app_label(l, "Dev"), "{l}");
        }
        assert!(!is_app_label("Work", ""));
        assert!(is_app_label("To be deleted", "") && is_app_label("Delete/2027-01-01", ""));
        assert!(!is_app_label("Delete/junk", ""));
        assert!(!is_app_label("Deleted", ""));
    }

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
            assert!(!needs(c, 11), "moved away: timer wake does not flag");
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
            // Triage left it in done (blocked sender, archive rule): the snooze stays.
            assert!(on_new_message(c, 10, false)?.ops.is_empty());
            assert!(get(c, 10)?.unwrap().snoozed_until.is_some());
            // Triage reopened it: the snooze ends.
            threads::set_container(c, 10, Container::NeedsAnswer)?;
            let out = on_new_message(c, 10, false)?;
            assert!(!out.ops.is_empty());
            assert_eq!(get(c, 10)?.unwrap(), ThreadState::default());
            assert!(!has_label(c, 10, SNOOZED_LABEL));
            Ok(())
        })
        .unwrap();
    }

    fn cfg() -> Config {
        Config::from_toml_str("[gmail]\nusername = \"me@gmail.com\"\n").unwrap()
    }

    #[test]
    fn reminder_fires_without_reply() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            add(c, 1, 10, "a@x.com", Container::Waiting);
            // Own message after the reminder was set does not count as a reply.
            assert!(set_reminder(c, 10, 5_000, 1_700_000_100)?);
            assert!(!set_reminder(c, 99, 5_000, 1)?);
            add(c, 2, 10, "me@gmail.com", Container::Waiting);
            assert!(due_reminders(c, 4_999)?.is_empty());
            assert_eq!(due_reminders(c, 5_000)?, vec![10]);
            let ops = fire_reminder(c, &cfg(), 10)?.unwrap();
            assert!(!ops.is_empty());
            assert_eq!(container(c, 10), "needs-answer");
            assert!(needs(c, 10));
            assert_eq!(get(c, 10)?.unwrap(), ThreadState::default());
            assert!(fire_reminder(c, &cfg(), 10)?.is_none());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn reminder_on_snoozed_thread_wakes_the_snooze() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            add(c, 1, 10, "a@x.com", Container::Waiting);
            snooze(c, 10, 9_000)?;
            set_reminder(c, 10, 5_000, 1_700_000_100)?;
            fire_reminder(c, &cfg(), 10)?.unwrap();
            assert_eq!(get(c, 10)?.unwrap(), ThreadState::default());
            assert!(!has_label(c, 10, SNOOZED_LABEL));
            assert_eq!(container(c, 10), "needs-answer");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn reminder_is_dropped_when_someone_replied() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            add(c, 1, 10, "a@x.com", Container::Waiting);
            set_reminder(c, 10, 5_000, 1_700_000_000)?;
            add(c, 2, 10, "a@x.com", Container::Waiting); // received after set_at
            assert!(fire_reminder(c, &cfg(), 10)?.is_none());
            assert_eq!(container(c, 10), "waiting");
            assert!(!needs(c, 10));
            assert_eq!(get(c, 10)?.unwrap().remind_at, None);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn foreign_mail_clears_reminder_but_own_does_not() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            add(c, 1, 10, "a@x.com", Container::Waiting);
            set_reminder(c, 10, 5_000, 1)?;
            on_new_message(c, 10, true)?;
            assert_eq!(get(c, 10)?.unwrap().remind_at, Some(5_000));
            on_new_message(c, 10, false)?;
            assert_eq!(get(c, 10)?.unwrap().remind_at, None);
            set_reminder(c, 10, 5_000, 1)?;
            set_reminder(c, 10, 0, 2)?;
            assert_eq!(get(c, 10)?.unwrap(), ThreadState::default());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn mute_archives_and_keeps_new_mail_out_of_the_inbox() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            add(c, 1, 10, "a@x.com", Container::NeedsAnswer);
            assert!(set_muted(c, 99, true)?.is_none());
            let ops = set_muted(c, 10, true)?.unwrap();
            assert_eq!(container(c, 10), "done");
            assert!(has_label(c, 10, MUTED_LABEL));
            assert!(get(c, 10)?.unwrap().muted);
            assert_eq!(threads::get_thread(c, 10)?.unwrap().unread_count, 0);
            assert!(ops.iter().any(|o| matches!(o, GmailOp::Flags { add, .. }
                if add.contains(&"\\Seen".to_string()))));

            // New mail from someone else lands back in needs-answer, unread; mute undoes that.
            add(c, 2, 10, "a@x.com", Container::NeedsAnswer);
            threads::set_container(c, 10, Container::NeedsAnswer)?; // what triage did
            wf::set_needs_action(c, 10, true)?;
            let out = on_new_message(c, 10, false)?;
            assert_eq!(out.container, Some(Container::Done));
            assert!(out.container_changed);
            assert_eq!(container(c, 10), "done");
            assert_eq!(threads::get_thread(c, 10)?.unwrap().unread_count, 0);
            assert!(!needs(c, 10));
            assert!(out.ops.iter().any(|o| matches!(o, GmailOp::Flags { .. })));
            // Own mail: nothing.
            assert_eq!(on_new_message(c, 10, true)?, NewMessageOutcome::default());

            set_muted(c, 10, false)?.unwrap();
            assert!(!get(c, 10)?.unwrap().muted && !has_label(c, 10, MUTED_LABEL));
            assert_eq!(on_new_message(c, 10, false)?, NewMessageOutcome::default());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn set_aside_flags_newest_message_and_lists_across_containers() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            add(c, 1, 10, "a@x.com", Container::Feed);
            add(c, 2, 10, "a@x.com", Container::Feed);
            add(c, 3, 20, "a@x.com", Container::Done);
            add(c, 4, 30, "a@x.com", Container::Waiting);
            assert!(set_pinned(c, 99, true)?.is_none());
            let ops = set_pinned(c, 10, true)?.unwrap();
            assert_eq!(
                ops,
                vec![GmailOp::Flags {
                    uids: vec![2],
                    add: vec!["\\Flagged".into()],
                    remove: vec![]
                }]
            );
            set_pinned(c, 20, true)?;
            assert!(get(c, 10)?.unwrap().pinned);
            let ids: Vec<i64> = pinned_threads(c, 10)?.iter().map(|t| t.gm_thrid).collect();
            assert_eq!(ids, vec![20, 10]); // newest first, any container
            let ops = set_pinned(c, 10, false)?.unwrap();
            assert!(matches!(&ops[0], GmailOp::Flags { uids, remove, .. }
                if remove == &["\\Flagged"] && uids.len() == 2));
            assert!(!get(c, 10)?.unwrap().pinned);
            assert_eq!(pinned_threads(c, 10)?.len(), 1);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn todo_mark_and_put_back() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            add(c, 1, 10, "a@x.com", Container::Waiting);
            assert!(set_todo(c, 99, true, None)?.is_none());
            let ops = set_todo(c, 10, true, None)?.unwrap();
            assert_eq!(container(c, 10), "done");
            assert!(has_label(c, 10, TODO_LABEL));
            let st = get(c, 10)?.unwrap();
            assert!(st.todo);
            assert_eq!(todo_prev(c, 10)?.as_deref(), Some("waiting"));
            assert!(ops.iter().any(|o| matches!(o, GmailOp::Labels { add, .. }
                if add.contains(&TODO_LABEL.to_string()))));
            // Marking again keeps the original destination.
            set_todo(c, 10, true, None)?;
            assert_eq!(todo_prev(c, 10)?.as_deref(), Some("waiting"));
            set_todo(c, 10, false, None)?.unwrap();
            assert_eq!(container(c, 10), "waiting");
            assert!(!has_label(c, 10, TODO_LABEL) && todo_prev(c, 10)?.is_none());
            // From done: needs-answer.
            add(c, 2, 11, "a@x.com", Container::Done);
            set_todo(c, 11, true, None)?;
            assert_eq!(todo_prev(c, 11)?.as_deref(), Some("needs-answer"));
            // Complete then undo: the remembered container comes back with `prev`.
            add(c, 3, 12, "a@x.com", Container::Feed);
            set_todo(c, 12, true, None)?;
            set_todo(c, 12, false, None)?;
            assert_eq!(container(c, 12), "feed");
            set_todo(c, 12, true, None)?;
            set_todo(c, 12, false, None)?;
            set_todo(c, 12, true, Some("feed"))?;
            assert_eq!(todo_prev(c, 12)?.as_deref(), Some("feed"));
            assert_eq!(container(c, 12), "done");
            // Moved away meanwhile: put back only drops the label.
            threads::set_container(c, 11, Container::Feed)?;
            set_todo(c, 11, false, None)?;
            assert_eq!(container(c, 11), "feed");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn todo_clear_for_move() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            add(c, 1, 10, "a@x.com", Container::Feed);
            assert!(clear_todo_for_move(c, 10)?.is_empty());
            set_todo(c, 10, true, None)?;
            let ops = clear_todo_for_move(c, 10)?;
            assert!(!ops.is_empty());
            assert!(!has_label(c, 10, TODO_LABEL) && todo_prev(c, 10)?.is_none());
            assert_eq!(container(c, 10), "done");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn todo_list_counts_and_new_mail() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            add(c, 1, 10, "a@x.com", Container::Feed);
            add(c, 2, 20, "a@x.com", Container::Feed);
            add(c, 3, 30, "a@x.com", Container::Feed);
            set_todo(c, 10, true, None)?;
            set_todo(c, 20, true, None)?;
            threads::mark_thread_read(c, 10)?;
            threads::mark_thread_read(c, 20)?;
            let ids: Vec<i64> = todo_threads(c, 10)?.iter().map(|t| t.gm_thrid).collect();
            assert_eq!(ids, vec![20, 10]);
            assert_eq!(todo_counts(c)?, (2, 0));
            // Own mail: nothing. Foreign mail triage moved out of done: back, unread.
            assert_eq!(on_new_message(c, 10, true)?, NewMessageOutcome::default());
            add(c, 4, 10, "a@x.com", Container::NeedsAnswer);
            threads::set_container(c, 10, Container::NeedsAnswer)?; // what triage did
            wf::set_needs_action(c, 10, true)?;
            let out = on_new_message(c, 10, false)?;
            assert_eq!(out.container, Some(Container::Done));
            assert!(out.container_changed);
            assert_eq!(container(c, 10), "done");
            assert!(needs(c, 10), "needs_action left as triage set it");
            assert_eq!(threads::get_thread(c, 10)?.unwrap().unread_count, 1);
            assert_eq!(todo_counts(c)?, (2, 1));
            // Not a to-do: untouched.
            assert_eq!(on_new_message(c, 30, false)?, NewMessageOutcome::default());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn parked_counts_sync_problems_from_imap_queue() {
        use crate::db::imap_queue::{self, MAX_TRIES, Op};
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let op = Op::Flags {
                uids: vec![1],
                add: vec!["\\Seen".into()],
                remove: vec![],
            };
            let id = imap_queue::push(c, Some(7), &op, 0)?;
            imap_queue::push(c, Some(8), &op, 0)?;
            assert_eq!(parked_counts(c, 0)?.sync_problems, 0);
            for _ in 0..MAX_TRIES {
                imap_queue::failed(c, &[id], "NO", 0)?;
            }
            assert_eq!(parked_counts(c, 0)?.sync_problems, 1);
            Ok(())
        })
        .unwrap();
    }
}
