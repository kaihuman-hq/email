//! Organize tools of the agent API: `set_labels`, `move_thread`, `set_todo`, `mark_read`,
//! `set_project`. Up to 20 threads per call, validated completely before the first write; every
//! local change is mirrored to Gmail by rows of `imap_queue`, stored in the caller's transaction
//! (the change, the queue rows, the idempotency record and the audit row commit together).
//!
//! What these tools cannot do, by construction: save a rule or a sender decision, trash, mark
//! spam, mute, snooze, create or rename a label or project, touch app-managed labels, or move
//! mail out of the Screener (the owner's decision there is what keeps unknown senders' text away
//! from the agent).

use rusqlite::Connection;
use serde::Deserialize;
use serde_json::json;

use super::ops::Done;
use super::ops_read::{err, thread_id, thread_is_security};
use super::shape;
use crate::config::Config;
use crate::db::threads::{Container, ThreadRow};
use crate::db::workflow::GmailOp;
use crate::db::{DbResult, agent_data as data, imap_queue, projects, read_state};
use crate::db::{thread_state, threads, workflow as wf};
use crate::workflow::smart::Effects;

/// Threads per call.
pub const MAX_THREADS: usize = 20;
const MAX_NAMES: usize = 10;
const SYSTEM_NAMES: [&str; 12] = [
    "inbox",
    "sent",
    "spam",
    "trash",
    "bin",
    "junk",
    "drafts",
    "starred",
    "important",
    "all mail",
    "chats",
    "unread",
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LabelArgs {
    pub threads: Vec<String>,
    #[serde(default)]
    pub add: Vec<String>,
    #[serde(default)]
    pub remove: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoveArgs {
    pub threads: Vec<String>,
    pub container: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TodoArgs {
    pub threads: Vec<String>,
    pub todo: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadArgs {
    pub threads: Vec<String>,
    pub read: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectArgs {
    pub threads: Vec<String>,
    pub project: String,
}

/// The threads of a call: 1 to 20 distinct live threads, or the refusal.
fn pick(
    conn: &Connection,
    cfg: &Config,
    list: &[String],
) -> DbResult<Result<Vec<ThreadRow>, Done>> {
    if list.is_empty() {
        return Ok(Err(err("invalid_arguments", "threads is empty")));
    }
    if list.len() > MAX_THREADS {
        return Ok(Err(err("too_many_threads", "at most 20 threads per call")));
    }
    let mut ids = Vec::new();
    for s in list {
        match thread_id(s) {
            Some(id) => {
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
            None => {
                return Ok(Err(err(
                    "invalid_arguments",
                    "thread ids are decimal numbers",
                )));
            }
        }
    }
    let mut rows = Vec::new();
    for id in ids {
        match data::live_thread(conn, id)? {
            Some(t) => {
                if thread_is_security(conn, cfg, &t)? {
                    return Ok(Err(err(
                        "withheld_thread",
                        &format!(
                            "thread {id} holds mail the owner keeps from agents; nothing was changed"
                        ),
                    )));
                }
                rows.push(t);
            }
            None => {
                return Ok(Err(err(
                    "not_found",
                    &format!("no such thread: {id}; nothing was changed"),
                )));
            }
        }
    }
    Ok(Ok(rows))
}

fn queue(conn: &Connection, ops: Vec<GmailOp>, now: i64) -> DbResult<()> {
    for op in ops {
        imap_queue::push_gmail_op(conn, op, now)?;
    }
    Ok(())
}

fn answer(changed: Vec<i64>, total: usize) -> Done {
    let n = changed.len();
    Done::ok(
        json!({
            "updated": n,
            "unchanged": total - n,
            "threads": changed.iter().map(i64::to_string).collect::<Vec<_>>(),
        }),
        n as i64,
    )
}

fn in_screener(rows: &[ThreadRow]) -> Option<Done> {
    rows.iter().any(|t| t.container == "screener").then(|| {
        err(
            "screener_thread",
            "threads in the Screener wait for the owner's decision; nothing was changed",
        )
    })
}

// ---------- set_labels ----------

/// The stored spelling of an existing, agent-usable label, or why not.
fn usable(known: &[String], cfg: &Config, name: &str) -> Result<String, ()> {
    let n = name.trim();
    if n.is_empty()
        || n.chars().count() > 100
        || shape::line(n, 200) != n
        || n.starts_with('\\')
        || n.starts_with('[')
        || SYSTEM_NAMES.iter().any(|s| n.eq_ignore_ascii_case(s))
        || !crate::imap::labels::is_user_label(n)
        || crate::imap::labels::is_project(n)
        || projects::is_project(n)
        || thread_state::is_app_label(n, &cfg.dev.label)
    {
        return Err(());
    }
    let hit = known
        .iter()
        .find(|k| k.as_str() == n)
        .or_else(|| known.iter().find(|k| k.eq_ignore_ascii_case(n)))
        .ok_or(())?;
    // The stored name must itself be usable (a stored `Muted` spelling never gets here).
    if thread_state::is_app_label(hit, &cfg.dev.label) || projects::is_project(hit) {
        return Err(());
    }
    Ok(hit.clone())
}

pub fn set_labels(conn: &Connection, cfg: &Config, a: LabelArgs, now: i64) -> DbResult<Done> {
    if a.add.len() > MAX_NAMES || a.remove.len() > MAX_NAMES {
        return Ok(err(
            "invalid_arguments",
            "at most 10 labels in add and in remove",
        ));
    }
    if a.add.is_empty() && a.remove.is_empty() {
        return Ok(err("invalid_arguments", "add or remove at least one label"));
    }
    let known: Vec<String> = wf::list_labels(conn)?.into_iter().map(|l| l.name).collect();
    let (mut add, mut remove, mut refused) = (Vec::new(), Vec::new(), Vec::new());
    for (src, dst) in [(&a.add, &mut add), (&a.remove, &mut remove)] {
        for n in src {
            match usable(&known, cfg, n) {
                Ok(k) => {
                    if !dst.contains(&k) {
                        dst.push(k);
                    }
                }
                Err(()) => refused.push(shape::line(n, 100)),
            }
        }
    }
    if !refused.is_empty() {
        return Ok(Done::error(json!({
            "error": "label_refused",
            "note": "only existing user labels can be used; app labels, projects, system labels and new names are refused; nothing was changed",
            "refused": refused,
        })));
    }
    if add.iter().any(|l| remove.contains(l)) {
        return Ok(err(
            "invalid_arguments",
            "a label is in both add and remove",
        ));
    }
    let rows = match pick(conn, cfg, &a.threads)? {
        Ok(r) => r,
        Err(d) => return Ok(d),
    };
    let effects = Effects {
        add_labels: add,
        remove_labels: remove,
        ..Effects::default()
    };
    let mut changed = Vec::new();
    for t in &rows {
        let before = wf::thread_labels(conn, t.gm_thrid)?;
        if let Some(applied) = wf::apply_effects(conn, t.gm_thrid, &effects)? {
            if wf::thread_labels(conn, t.gm_thrid)? != before {
                changed.push(t.gm_thrid);
            }
            queue(conn, applied.ops, now)?;
        }
    }
    Ok(answer(changed, rows.len()))
}

// ---------- move_thread ----------

fn target(name: &str) -> Option<Container> {
    Some(match name {
        "needs-answer" => Container::NeedsAnswer,
        "waiting" => Container::Waiting,
        "feed" => Container::Feed,
        "records" | "paper-trail" => Container::PaperTrail,
        "done" => Container::Done,
        _ => return None,
    })
}

/// The same local steps as a move in the app, and no rule.
pub fn move_thread(conn: &Connection, cfg: &Config, a: MoveArgs, now: i64) -> DbResult<Done> {
    let Some(target) = target(&a.container) else {
        return Ok(err(
            "container_refused",
            "containers: needs-answer, waiting, feed, records, done",
        ));
    };
    let rows = match pick(conn, cfg, &a.threads)? {
        Ok(r) => r,
        Err(d) => return Ok(d),
    };
    if let Some(d) = in_screener(&rows) {
        return Ok(d);
    }
    let mut changed = Vec::new();
    for t in &rows {
        let id = t.gm_thrid;
        let todo_ops = thread_state::clear_todo_for_move(conn, id)?;
        let prev = threads::set_container(conn, id, target)?;
        let mut ops = wf::merge_ops(todo_ops);
        if let Some(prev) = prev.filter(|p| *p != target) {
            let (add, remove) = crate::imap::sync::thread_move_delta(Some(prev), target);
            ops.push(GmailOp::Labels {
                gm_thrid: Some(id),
                uids: threads::thread_uids(conn, id)?,
                add,
                remove,
            });
            changed.push(id);
        }
        queue(conn, ops, now)?;
    }
    Ok(answer(changed, rows.len()))
}

// ---------- set_todo / mark_read / set_project ----------

pub fn set_todo(conn: &Connection, cfg: &Config, a: TodoArgs, now: i64) -> DbResult<Done> {
    let rows = match pick(conn, cfg, &a.threads)? {
        Ok(r) => r,
        Err(d) => return Ok(d),
    };
    if let Some(d) = in_screener(&rows) {
        return Ok(d);
    }
    let mut changed = Vec::new();
    for t in &rows {
        let was = thread_state::get(conn, t.gm_thrid)?.is_some_and(|s| s.todo);
        if let Some(ops) = thread_state::set_todo(conn, t.gm_thrid, a.todo, None)? {
            if was != a.todo {
                changed.push(t.gm_thrid);
            }
            queue(conn, ops, now)?;
        }
    }
    Ok(answer(changed, rows.len()))
}

pub fn mark_read(conn: &Connection, cfg: &Config, a: ReadArgs, now: i64) -> DbResult<Done> {
    let rows = match pick(conn, cfg, &a.threads)? {
        Ok(r) => r,
        Err(d) => return Ok(d),
    };
    let mut changed = Vec::new();
    for t in &rows {
        let uids = if a.read {
            threads::mark_thread_read(conn, t.gm_thrid)?
        } else {
            read_state::mark_thread_unread(conn, t.gm_thrid)?.unwrap_or_default()
        };
        if uids.is_empty() {
            continue;
        }
        changed.push(t.gm_thrid);
        let seen = vec!["\\Seen".to_string()];
        let (add, remove) = if a.read {
            (seen, Vec::new())
        } else {
            (Vec::new(), seen)
        };
        queue(conn, vec![GmailOp::Flags { uids, add, remove }], now)?;
    }
    Ok(answer(changed, rows.len()))
}

pub fn set_project(conn: &Connection, cfg: &Config, a: ProjectArgs, now: i64) -> DbResult<Done> {
    let name = a.project.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Ok(err(
            "invalid_arguments",
            "project is an existing project name",
        ));
    }
    let Some(stored) = projects::find(conn, name)? else {
        return Ok(err(
            "unknown_project",
            "only existing projects can be used; see list_projects",
        ));
    };
    let rows = match pick(conn, cfg, &a.threads)? {
        Ok(r) => r,
        Err(d) => return Ok(d),
    };
    let mut changed = Vec::new();
    for t in &rows {
        if projects::set_thread(conn, t.gm_thrid, &stored, true, now)? {
            changed.push(t.gm_thrid);
        }
    }
    Ok(answer(changed, rows.len()))
}
