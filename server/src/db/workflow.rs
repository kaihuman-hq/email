//! Workflow storage: stacks (`threads.group_*`), `needs_action`, user labels
//! (`gmail_labels`, `thread_labels`), the spam snapshot and [`apply_effects`], the
//! single place that mutates a thread for rules / bulk actions and returns the
//! Gmail operations that mirror the change.

use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, Row, params, params_from_iter};
use serde::Serialize;

use super::filters::ListFilter;
use super::threads::{self, THREAD_COLS, ThreadRow};
use super::{Container, DbResult, now_unix};
use crate::config::Config;
use crate::imap::labels::{is_project, is_user_label};
use crate::workflow::smart::Effects;
use crate::workflow::{Facts, Group, Headers};

/// A Gmail mutation produced by a local change (queued as an `ImapCommand`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum GmailOp {
    /// `UID STORE ±X-GM-LABELS`. Empty `uids` + `gm_thrid` = whole thread at run time.
    Labels {
        gm_thrid: Option<i64>,
        uids: Vec<u32>,
        add: Vec<String>,
        remove: Vec<String>,
    },
    /// `UID STORE ±FLAGS` (e.g. `\Seen`).
    Flags {
        uids: Vec<u32>,
        add: Vec<String>,
        remove: Vec<String>,
    },
}

/// Combine ops with identical label/flag sets into one STORE each.
pub fn merge_ops(ops: Vec<GmailOp>) -> Vec<GmailOp> {
    let mut out: Vec<GmailOp> = Vec::new();
    for op in ops {
        let merged = out.iter_mut().any(|o| match (o, &op) {
            (
                GmailOp::Labels {
                    gm_thrid: g,
                    uids,
                    add,
                    remove,
                },
                GmailOp::Labels {
                    uids: u2,
                    add: a2,
                    remove: r2,
                    ..
                },
            ) if add == a2 && remove == r2 && !u2.is_empty() && !uids.is_empty() => {
                *g = None;
                uids.extend(u2);
                true
            }
            (
                GmailOp::Flags { uids, add, remove },
                GmailOp::Flags {
                    uids: u2,
                    add: a2,
                    remove: r2,
                },
            ) if add == a2 && remove == r2 => {
                uids.extend(u2);
                true
            }
            _ => false,
        });
        if !merged {
            out.push(op);
        }
    }
    for op in &mut out {
        let (GmailOp::Labels { uids, .. } | GmailOp::Flags { uids, .. }) = op;
        uids.sort_unstable();
        uids.dedup();
    }
    out
}

/// A thread with its workflow metadata (list rows of every workflow view).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ThreadInfo {
    #[serde(flatten)]
    pub thread: ThreadRow,
    pub group: Option<Group>,
    pub needs_action: bool,
    /// User labels (decoded), sorted; project labels are in `projects`.
    pub labels: Vec<String>,
    /// Project names (label `Projects/<name>`), sorted.
    pub projects: Vec<String>,
}

const INFO_COLS: &str = "t.group_kind, t.group_key, t.group_title, t.needs_action";

/// Row → info without labels (filled by [`query_infos`]).
fn info_from_row(r: &Row<'_>) -> rusqlite::Result<ThreadInfo> {
    let thread = ThreadRow::from_row(r)?;
    let kind: Option<String> = r.get("group_kind")?;
    let key: Option<String> = r.get("group_key")?;
    let title: Option<String> = r.get("group_title")?;
    Ok(ThreadInfo {
        group: match (kind, key) {
            (Some(kind), Some(key)) => Some(Group {
                kind,
                title: title.unwrap_or_else(|| key.clone()),
                key,
            }),
            _ => None,
        },
        needs_action: r.get("needs_action")?,
        labels: Vec::new(),
        projects: Vec::new(),
        thread,
    })
}

fn query_infos(
    conn: &Connection,
    where_order: &str,
    p: impl rusqlite::Params,
) -> DbResult<Vec<ThreadInfo>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {THREAD_COLS}, {INFO_COLS} FROM threads t {where_order}"
    ))?;
    let mut out: Vec<ThreadInfo> = stmt
        .query_map(p, info_from_row)?
        .collect::<Result<_, _>>()?;
    for t in &mut out {
        let (projects, labels) = split_projects(thread_labels(conn, t.thread.gm_thrid)?);
        t.labels = labels;
        t.projects = projects;
    }
    Ok(out)
}

/// Split a thread's labels into (project names, other labels); the `Projects` parent is
/// dropped from both.
pub fn split_projects(all: Vec<String>) -> (Vec<String>, Vec<String>) {
    let mut projects = Vec::new();
    let mut labels = Vec::new();
    for l in all {
        if let Some(n) = super::projects::name_of(&l) {
            projects.push(n.to_string());
        } else if !is_project(&l) {
            labels.push(l);
        }
    }
    (projects, labels)
}

pub fn thread_info(conn: &Connection, gm_thrid: i64) -> DbResult<Option<ThreadInfo>> {
    Ok(query_infos(conn, "WHERE t.gm_thrid = ?1", [gm_thrid])?
        .into_iter()
        .next())
}

/// Set (or clear) a thread's stack. Returns `true` when it changed.
pub fn set_group(conn: &Connection, gm_thrid: i64, g: Option<&Group>) -> DbResult<bool> {
    Ok(conn.execute(
        "UPDATE threads SET group_kind = ?2, group_key = ?3, group_title = ?4
         WHERE gm_thrid = ?1 AND (group_key IS NOT ?3 OR group_kind IS NOT ?2
               OR group_title IS NOT ?4)",
        params![
            gm_thrid,
            g.map(|g| &g.kind),
            g.map(|g| &g.key),
            g.map(|g| &g.title)
        ],
    )? > 0)
}

/// Set the needs-action flag. Returns `false` when the thread does not exist.
pub fn set_needs_action(conn: &Connection, gm_thrid: i64, on: bool) -> DbResult<bool> {
    Ok(conn.execute(
        "UPDATE threads SET needs_action = ?2 WHERE gm_thrid = ?1",
        params![gm_thrid, on],
    )? > 0)
}

/// `threads.dev`: detected with the stacks (recomputed).
pub const DEV_AUTO: i64 = 1;
/// `threads.dev`: moved to Dev by hand (never changed by recompute).
pub const DEV_MANUAL: i64 = 2;

/// Set the detected-dev flag. A manual flag stays. Returns `true` when it changed.
pub fn set_dev_auto(conn: &Connection, gm_thrid: i64, on: bool) -> DbResult<bool> {
    Ok(conn.execute(
        "UPDATE threads SET dev = ?2 WHERE gm_thrid = ?1 AND dev < ?3 AND dev != ?2",
        params![gm_thrid, i64::from(on), DEV_MANUAL],
    )? > 0)
}

/// Move a thread to Dev by hand. Returns `true` when it changed.
pub fn set_dev_manual(conn: &Connection, gm_thrid: i64) -> DbResult<bool> {
    Ok(conn.execute(
        "UPDATE threads SET dev = ?2 WHERE gm_thrid = ?1 AND dev != ?2",
        params![gm_thrid, DEV_MANUAL],
    )? > 0)
}

/// Dev threads not in `done`: needs-action first, then newest first.
pub fn dev_threads(conn: &Connection, limit: i64) -> DbResult<Vec<ThreadInfo>> {
    query_infos(
        conn,
        "WHERE t.dev > 0 AND t.container != 'done'
         ORDER BY t.needs_action DESC, t.last_message_at DESC LIMIT ?1",
        [limit],
    )
}

/// Stacks of the dev threads (not in `done`): needs-action stacks first, then newest.
pub fn dev_stacks(conn: &Connection) -> DbResult<Vec<GroupSummary>> {
    let mut stmt = conn.prepare_cached(
        "SELECT t.group_key, MAX(t.group_kind), MAX(t.group_title), COUNT(*),
                SUM(t.unread_count > 0), SUM(t.needs_action), MAX(t.last_message_at)
         FROM threads t WHERE t.dev > 0 AND t.container != 'done' AND t.group_key IS NOT NULL
         GROUP BY t.group_key
         ORDER BY SUM(t.needs_action) > 0 DESC, MAX(t.last_message_at) DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(GroupSummary {
            key: r.get(0)?,
            kind: r.get(1)?,
            title: r.get(2)?,
            threads: r.get(3)?,
            unread_threads: r.get(4)?,
            needs_action: r.get(5)?,
            latest_at: r.get(6)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// (threads, unread-or-needs count) of the Dev view: threads needing you or unread.
pub fn dev_attention(conn: &Connection) -> DbResult<(i64, i64)> {
    Ok(conn.query_row(
        "SELECT COUNT(*), COALESCE(SUM(unread_count > 0 OR needs_action = 1), 0)
         FROM threads WHERE dev > 0 AND container != 'done'",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?)
}

/// Flagged threads not in `done`, newest first.
pub fn needs_action_threads(conn: &Connection, limit: i64) -> DbResult<Vec<ThreadInfo>> {
    needs_action_threads_filtered(conn, &ListFilter::none(), limit)
}

/// `WHERE` of the Needs you view (shared by the list and its count).
const NEEDS_WHERE: &str = "t.needs_action = 1 AND t.container != 'done' AND t.trashed_at IS NULL";

/// [`needs_action_threads`] narrowed by quick filters (applied before the limit).
pub fn needs_action_threads_filtered(
    conn: &Connection,
    f: &ListFilter,
    limit: i64,
) -> DbResult<Vec<ThreadInfo>> {
    needs_action_threads_after(conn, f, limit, None)
}

/// [`needs_action_threads_filtered`] after a keyset cursor (fix WP-1).
pub fn needs_action_threads_after(
    conn: &Connection,
    f: &ListFilter,
    limit: i64,
    after: Option<super::keyset::Cursor>,
) -> DbResult<Vec<ThreadInfo>> {
    let (extra, vals) = f.sql("t", 2);
    let (ks, kvals) = super::keyset::clause(after, 2 + vals.len());
    let mut p: Vec<Value> = vec![limit.into()];
    p.extend(vals);
    p.extend(kvals);
    query_infos(
        conn,
        &format!(
            "WHERE {NEEDS_WHERE}{extra}{ks} ORDER BY t.last_message_at DESC, t.gm_thrid DESC LIMIT ?1"
        ),
        params_from_iter(p),
    )
}

/// Threads in the Needs you view matching the quick filters.
pub fn count_needs_action(conn: &Connection, f: &ListFilter) -> DbResult<i64> {
    let (extra, vals) = f.sql("t", 1);
    Ok(conn.query_row(
        &format!("SELECT COUNT(*) FROM threads t WHERE {NEEDS_WHERE}{extra}"),
        params_from_iter(vals),
        |r| r.get(0),
    )?)
}

/// One stack in a list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GroupSummary {
    pub key: String,
    pub kind: String,
    pub title: String,
    pub threads: i64,
    pub unread_threads: i64,
    pub needs_action: i64,
    pub latest_at: i64,
}

/// SQL filter for an optional container (`None` = every container but `done`).
fn container_filter(c: Option<Container>) -> (&'static str, String) {
    match c {
        Some(c) => ("t.container = ?", c.as_str().to_string()),
        None => ("t.container != ?", Container::Done.as_str().to_string()),
    }
}

/// Stacks with counts, most recently active first.
pub fn list_groups(conn: &Connection, container: Option<Container>) -> DbResult<Vec<GroupSummary>> {
    let (filter, value) = container_filter(container);
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT t.group_key, MAX(t.group_kind), MAX(t.group_title), COUNT(*),
                SUM(t.unread_count > 0), SUM(t.needs_action), MAX(t.last_message_at)
         FROM threads t WHERE t.group_key IS NOT NULL AND t.trashed_at IS NULL AND {filter}
         GROUP BY t.group_key ORDER BY MAX(t.last_message_at) DESC"
    ))?;
    let rows = stmt.query_map([value], |r| {
        Ok(GroupSummary {
            key: r.get(0)?,
            kind: r.get(1)?,
            title: r.get(2)?,
            threads: r.get(3)?,
            unread_threads: r.get(4)?,
            needs_action: r.get(5)?,
            latest_at: r.get(6)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Threads of one stack, newest first.
pub fn group_threads(
    conn: &Connection,
    key: &str,
    container: Option<Container>,
    limit: i64,
) -> DbResult<Vec<ThreadInfo>> {
    let (filter, value) = container_filter(container);
    query_infos(
        conn,
        &format!(
            "WHERE t.group_key = ?1 AND t.trashed_at IS NULL AND {} ORDER BY t.last_message_at DESC LIMIT ?3",
            filter.replace('?', "?2")
        ),
        params![key, value, limit],
    )
}

/// Ids of every thread in a stack (bulk actions).
pub fn group_thread_ids(
    conn: &Connection,
    key: &str,
    container: Option<Container>,
) -> DbResult<Vec<i64>> {
    let (filter, value) = container_filter(container);
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT t.gm_thrid FROM threads t WHERE t.group_key = ?1 AND t.trashed_at IS NULL AND {}",
        filter.replace('?', "?2")
    ))?;
    let rows = stmt.query_map(params![key, value], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

// ---- labels -------------------------------------------------------------------

/// Replace the known Gmail user labels (after a LIST). While label jobs are pending, the
/// local view wins: a renamed / deleted name Gmail still lists is not re-added, a created /
/// renamed-to name it does not list yet is kept.
pub fn replace_gmail_labels(conn: &mut Connection, labels: &[String]) -> DbResult<()> {
    let tx = conn.transaction()?;
    let (gone, added) = super::imap_jobs::pending_label_names(&tx)?;
    let mut labels: Vec<String> = labels
        .iter()
        .filter(|l| !gone.contains(l))
        .cloned()
        .collect();
    for a in added {
        if !labels.contains(&a) {
            labels.push(a);
        }
    }
    tx.execute("DELETE FROM gmail_labels", [])?;
    for l in labels.iter().filter(|l| is_user_label(l)) {
        tx.execute(
            "INSERT OR IGNORE INTO gmail_labels (name, updated_at) VALUES (?1, ?2)",
            params![l, now_unix()],
        )?;
    }
    tx.commit()?;
    Ok(())
}

pub fn add_gmail_label(conn: &Connection, label: &str) -> DbResult<()> {
    conn.execute(
        "INSERT OR IGNORE INTO gmail_labels (name, updated_at) VALUES (?1, ?2)",
        params![label, now_unix()],
    )?;
    Ok(())
}

pub fn gmail_label_exists(conn: &Connection, label: &str) -> DbResult<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM gmail_labels WHERE name = ?1",
            [label],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LabelSummary {
    pub name: String,
    pub threads: i64,
    pub unread_threads: i64,
}

/// Known Gmail labels plus labels seen on stored threads, with thread counts. Projects
/// (`Projects`, `Projects/*`) are not labels here (see `db::projects`).
pub fn list_labels(conn: &Connection) -> DbResult<Vec<LabelSummary>> {
    use std::collections::HashMap;
    let mut counts: HashMap<String, (i64, i64)> = HashMap::new();
    let mut stmt = conn.prepare_cached(
        "SELECT tl.label, COUNT(*), COALESCE(SUM(t.unread_count > 0), 0)
         FROM thread_labels tl JOIN threads t ON t.gm_thrid = tl.gm_thrid
         WHERE t.trashed_at IS NULL GROUP BY tl.label",
    )?;
    for r in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, (r.get(1)?, r.get(2)?))))? {
        let (k, v) = r?;
        counts.insert(k, v);
    }
    // Labels with only trashed threads still count as seen (zero counts).
    let mut stmt = conn.prepare_cached(
        "SELECT name FROM gmail_labels UNION SELECT DISTINCT label FROM thread_labels",
    )?;
    let names: Vec<String> = stmt
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let mut out: Vec<LabelSummary> = names
        .into_iter()
        .filter(|name| !is_project(name))
        .map(|name| {
            let (threads, unread_threads) = counts.get(&name).copied().unwrap_or((0, 0));
            LabelSummary {
                name,
                threads,
                unread_threads,
            }
        })
        .collect();
    // SQLite NOCASE folds ASCII only; ties (names differing in case) fall back to bytes.
    out.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(out)
}

pub fn thread_labels(conn: &Connection, gm_thrid: i64) -> DbResult<Vec<String>> {
    let mut stmt =
        conn.prepare_cached("SELECT label FROM thread_labels WHERE gm_thrid = ?1 ORDER BY label")?;
    let rows = stmt.query_map([gm_thrid], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Rebuild `thread_labels` for a thread from its messages' `labels_json`.
pub fn refresh_thread_labels(conn: &Connection, gm_thrid: i64) -> DbResult<()> {
    let mut stmt = conn.prepare_cached("SELECT labels_json FROM messages WHERE gm_thrid = ?1")?;
    let mut labels: Vec<String> = stmt
        .query_map([gm_thrid], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?
        .iter()
        .flat_map(|j| serde_json::from_str::<Vec<String>>(j).unwrap_or_default())
        .filter(|l| is_user_label(l))
        .collect();
    labels.sort();
    labels.dedup();
    conn.execute("DELETE FROM thread_labels WHERE gm_thrid = ?1", [gm_thrid])?;
    for l in labels {
        conn.execute(
            "INSERT INTO thread_labels (gm_thrid, label) VALUES (?1, ?2)",
            params![gm_thrid, l],
        )?;
    }
    Ok(())
}

/// Threads carrying `label`, newest first.
pub fn label_threads(conn: &Connection, label: &str, limit: i64) -> DbResult<Vec<ThreadInfo>> {
    label_threads_filtered(conn, label, &ListFilter::none(), limit)
}

/// `WHERE` of a label view (`?1` = label; shared by the list and its count).
const LABEL_WHERE: &str =
    "t.gm_thrid IN (SELECT gm_thrid FROM thread_labels WHERE label = ?1) AND t.trashed_at IS NULL";

/// [`label_threads`] narrowed by quick filters (applied before the limit).
pub fn label_threads_filtered(
    conn: &Connection,
    label: &str,
    f: &ListFilter,
    limit: i64,
) -> DbResult<Vec<ThreadInfo>> {
    label_threads_after(conn, label, f, limit, None)
}

/// [`label_threads_filtered`] after a keyset cursor (fix WP-1).
pub fn label_threads_after(
    conn: &Connection,
    label: &str,
    f: &ListFilter,
    limit: i64,
    after: Option<super::keyset::Cursor>,
) -> DbResult<Vec<ThreadInfo>> {
    let (extra, vals) = f.sql("t", 3);
    let (ks, kvals) = super::keyset::clause(after, 3 + vals.len());
    let mut p: Vec<Value> = vec![label.to_string().into(), limit.into()];
    p.extend(vals);
    p.extend(kvals);
    query_infos(
        conn,
        &format!(
            "WHERE {LABEL_WHERE}{extra}{ks} ORDER BY t.last_message_at DESC, t.gm_thrid DESC LIMIT ?2"
        ),
        params_from_iter(p),
    )
}

/// Threads carrying `label` matching the quick filters.
pub fn count_label_threads(conn: &Connection, label: &str, f: &ListFilter) -> DbResult<i64> {
    let (extra, vals) = f.sql("t", 2);
    let mut p: Vec<Value> = vec![label.to_string().into()];
    p.extend(vals);
    Ok(conn.query_row(
        &format!("SELECT COUNT(*) FROM threads t WHERE {LABEL_WHERE}{extra}"),
        params_from_iter(p),
        |r| r.get(0),
    )?)
}

/// Add / remove labels on every stored message of a thread (local mirror of a STORE).
pub(crate) fn edit_message_labels(
    conn: &Connection,
    gm_thrid: i64,
    add: &[String],
    remove: &[String],
) -> DbResult<()> {
    let rows: Vec<(i64, String)> = conn
        .prepare_cached("SELECT id, labels_json FROM messages WHERE gm_thrid = ?1")?
        .query_map([gm_thrid], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    for (id, json) in rows {
        let mut labels: Vec<String> = serde_json::from_str(&json).unwrap_or_default();
        labels.retain(|l| !remove.contains(l));
        for a in add {
            if !labels.contains(a) {
                labels.push(a.clone());
            }
        }
        conn.execute(
            "UPDATE messages SET labels_json = ?2 WHERE id = ?1",
            params![id, serde_json::to_string(&labels)?],
        )?;
    }
    refresh_thread_labels(conn, gm_thrid)
}

// ---- effects -----------------------------------------------------------------

/// Result of [`apply_effects`] on one thread.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Applied {
    pub ops: Vec<GmailOp>,
    pub container_changed: bool,
    /// The thread was marked trashed (the sweeper commits it after the undo window).
    pub trashed: bool,
    /// Container after the effects (`None` = unchanged).
    pub container: Option<Container>,
}

/// Apply rule / bulk effects to a thread locally and return the Gmail ops that
/// mirror them. `None` when the thread does not exist.
pub fn apply_effects(conn: &Connection, gm_thrid: i64, e: &Effects) -> DbResult<Option<Applied>> {
    let Some(t) = threads::get_thread(conn, gm_thrid)? else {
        return Ok(None);
    };
    let mut out = Applied::default();
    if e.delete {
        let was: Option<i64> = conn.query_row(
            "SELECT trashed_at FROM threads WHERE gm_thrid = ?1",
            [gm_thrid],
            |r| r.get(0),
        )?;
        out.trashed = was.is_none() && super::trash::trash(conn, gm_thrid)?;
        out.container_changed = out.trashed;
        return Ok(Some(out));
    }
    let clean = |v: &[String]| -> Vec<String> {
        let mut v: Vec<String> = v
            .iter()
            .map(|l| l.trim().to_string())
            .filter(|l| is_user_label(l))
            .collect();
        v.dedup();
        v
    };
    let (mut add, mut remove) = (clean(&e.add_labels), clean(&e.remove_labels));
    let mut target = e.container;
    if let Some(days) = e.delete_after {
        use crate::workflow::delete_after as da;
        let new = da::label_for(now_unix(), days);
        let have = thread_labels(conn, gm_thrid)?;
        for l in have
            .iter()
            .filter(|l| l.starts_with(da::PREFIX) && **l != new)
        {
            remove.push(l.clone());
        }
        for l in [da::TO_BE_DELETED, new.as_str()] {
            if !have.iter().any(|h| h == l) && !add.iter().any(|a| a == l) {
                add.push(l.to_string());
            }
        }
        target = Some(Container::Done);
    }
    if e.dev {
        set_dev_manual(conn, gm_thrid)?;
        if let Some(l) = e.dev_label.as_deref().map(str::trim)
            && is_user_label(l)
            && !add.iter().any(|a| a == l)
            && !thread_labels(conn, gm_thrid)?.iter().any(|a| a == l)
        {
            add.push(l.to_string());
        }
    }
    let uids = threads::thread_uids(conn, gm_thrid)?;
    if !add.is_empty() || !remove.is_empty() {
        edit_message_labels(conn, gm_thrid, &add, &remove)?;
        out.ops.push(GmailOp::Labels {
            gm_thrid: Some(gm_thrid),
            uids: uids.clone(),
            add,
            remove,
        });
    }
    if let Some(target) = target {
        let prev: Container = t.container.parse().unwrap_or(Container::Screener);
        if prev != target {
            threads::set_container(conn, gm_thrid, target)?;
            let (add, remove) = crate::imap::sync::thread_move_delta(Some(prev), target);
            out.ops.push(GmailOp::Labels {
                gm_thrid: Some(gm_thrid),
                uids: uids.clone(),
                add,
                remove,
            });
            out.container_changed = true;
        }
        out.container = Some(target);
    }
    if e.mark_read {
        let read = threads::mark_thread_read(conn, gm_thrid)?;
        if !read.is_empty() {
            out.ops.push(GmailOp::Flags {
                uids: read,
                add: vec!["\\Seen".into()],
                remove: Vec::new(),
            });
        }
    }
    if let Some(on) = e.needs_action {
        set_needs_action(conn, gm_thrid, on)?;
    }
    if e.keep_newest {
        out.ops.extend(super::notice::keep_newest(conn, gm_thrid)?);
    }
    Ok(Some(out))
}

// ---- grouping / needs-action from stored mail --------------------------------

/// Newest message of a thread not sent by the user: (from, subject, body, headers).
fn latest_foreign(
    conn: &Connection,
    cfg: &Config,
    gm_thrid: i64,
) -> DbResult<Option<(String, String, String, Headers)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT from_addr, subject, body_text, headers_json FROM messages
         WHERE gm_thrid = ?1 ORDER BY received_at DESC, id DESC",
    )?;
    let rows = stmt.query_map([gm_thrid], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
        ))
    })?;
    for row in rows {
        let (from, subject, body, headers) = row?;
        if !cfg.is_own_address(&from) {
            let headers: Headers = serde_json::from_str(&headers).unwrap_or_default();
            return Ok(Some((from, subject, body, headers)));
        }
    }
    Ok(None)
}

/// Recompute every thread's stack from its newest foreign message. Returns the
/// number of threads whose stack changed.
pub fn recompute_groups(conn: &mut Connection, cfg: &Config) -> DbResult<usize> {
    let (mut total, mut after) = (0, i64::MIN);
    loop {
        let (n, last) = recompute_groups_batch(conn, cfg, after, 500)?;
        total += n;
        match last {
            Some(l) => after = l,
            None => return Ok(total),
        }
    }
}

/// [`recompute_groups`] for up to `limit` threads with `gm_thrid > after`. Returns
/// (changed, last id) with `None` once no threads remain.
pub fn recompute_groups_batch(
    conn: &mut Connection,
    cfg: &Config,
    after: i64,
    limit: i64,
) -> DbResult<(usize, Option<i64>)> {
    let engine = cfg.engine();
    let tx = conn.transaction()?;
    let ids: Vec<(i64, String, bool)> = tx
        .prepare_cached(
            "SELECT gm_thrid, container, suggest_feed FROM threads
             WHERE gm_thrid > ?1 ORDER BY gm_thrid LIMIT ?2",
        )?
        .query_map(params![after, limit], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut changed = 0;
    for (id, container, suggest_feed) in &ids {
        let (group, dev) = latest_foreign(&tx, cfg, *id)?
            .map(|(from, subject, body, headers)| {
                let f = Facts {
                    from_addr: &from,
                    subject: &subject,
                    body: &body,
                    bulk_hint: headers.is_empty() && (container == "feed" || *suggest_feed),
                    headers: &headers,
                };
                let g = engine.classify(&f);
                let dev = engine.is_dev(&f, g.as_ref());
                (g, dev)
            })
            .unwrap_or_default();
        // No `|`: both updates must run.
        let (g, d) = (
            set_group(&tx, *id, group.as_ref())?,
            set_dev_auto(&tx, *id, dev)?,
        );
        if g || d {
            changed += 1;
        }
    }
    tx.commit()?;
    Ok((changed, ids.last().map(|(id, _, _)| *id)))
}

const BACKFILL: &str = "workflow_backfill_v1";

/// One-time backfill for rows stored before migration 004: `thread_labels` from
/// stored labels and `needs_action` from stored GitHub mail. Returns flagged threads.
pub fn backfill(conn: &mut Connection, cfg: &Config) -> DbResult<usize> {
    let engine = cfg.engine();
    let tx = conn.transaction()?;
    let pending = tx
        .query_row(
            "SELECT 1 FROM pending_repairs WHERE name = ?1",
            [BACKFILL],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    if !pending {
        return Ok(0);
    }
    let ids: Vec<(i64, String)> = tx
        .prepare("SELECT gm_thrid, container FROM threads")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut flagged = 0;
    for (id, container) in ids {
        refresh_thread_labels(&tx, id)?;
        if container == Container::Done.as_str() {
            continue;
        }
        if let Some((from, subject, body, headers)) = latest_foreign(&tx, cfg, id)? {
            let f = Facts {
                from_addr: &from,
                subject: &subject,
                body: &body,
                headers: &headers,
                bulk_hint: false,
            };
            if engine.needs_action(&f, engine.classify(&f).as_ref()) {
                set_needs_action(&tx, id, true)?;
                flagged += 1;
            }
        }
    }
    tx.execute("DELETE FROM pending_repairs WHERE name = ?1", [BACKFILL])?;
    tx.commit()?;
    Ok(flagged)
}

// ---- spam ----------------------------------------------------------------------

/// One message of the spam snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SpamRow {
    pub gm_msgid: i64,
    pub gm_thrid: i64,
    pub uid: u32,
    pub uid_validity: u32,
    pub from_addr: String,
    pub from_name: String,
    pub subject: String,
    pub snippet: String,
    pub received_at: i64,
}

fn spam_from_row(r: &Row<'_>) -> rusqlite::Result<SpamRow> {
    Ok(SpamRow {
        gm_msgid: r.get("gm_msgid")?,
        gm_thrid: r.get("gm_thrid")?,
        uid: r.get("uid")?,
        uid_validity: r.get("uid_validity")?,
        from_addr: r.get("from_addr")?,
        from_name: r.get("from_name")?,
        subject: r.get("subject")?,
        snippet: r.get("snippet")?,
        received_at: r.get("received_at")?,
    })
}

/// Replace the spam snapshot.
pub fn replace_spam(conn: &mut Connection, rows: &[SpamRow]) -> DbResult<()> {
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM spam_messages", [])?;
    for s in rows {
        tx.execute(
            "INSERT OR REPLACE INTO spam_messages (gm_msgid, gm_thrid, uid, uid_validity, from_addr,
                from_name, subject, snippet, received_at, fetched_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![
                s.gm_msgid,
                s.gm_thrid,
                s.uid,
                s.uid_validity,
                s.from_addr,
                s.from_name,
                s.subject,
                s.snippet,
                s.received_at,
                now_unix()
            ],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// Spam snapshot, newest first.
pub fn list_spam(conn: &Connection) -> DbResult<Vec<SpamRow>> {
    let mut stmt = conn
        .prepare_cached("SELECT * FROM spam_messages ORDER BY received_at DESC, gm_msgid DESC")?;
    let rows = stmt.query_map([], spam_from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn get_spam(conn: &Connection, gm_msgid: i64) -> DbResult<Option<SpamRow>> {
    Ok(conn
        .query_row(
            "SELECT * FROM spam_messages WHERE gm_msgid = ?1",
            [gm_msgid],
            spam_from_row,
        )
        .optional()?)
}

pub fn delete_spam(conn: &Connection, gm_msgid: i64) -> DbResult<bool> {
    Ok(conn.execute("DELETE FROM spam_messages WHERE gm_msgid = ?1", [gm_msgid])? > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use crate::db::threads::{NewMessage, upsert_message};

    fn cfg() -> Config {
        Config::from_toml_str("[gmail]\nusername = \"me@gmail.com\"\n").unwrap()
    }

    fn msg(msgid: i64, thrid: i64, from: &str, subject: &str, labels: &[&str]) -> NewMessage {
        NewMessage {
            gm_msgid: msgid,
            gm_thrid: thrid,
            imap_uid: msgid as u32,
            message_id_header: format!("<{msgid}@t>"),
            from_addr: from.into(),
            subject: subject.into(),
            body_text: "body".into(),
            labels: labels.iter().map(|s| s.to_string()).collect(),
            received_at: msgid * 10,
            ..Default::default()
        }
    }

    fn group(key: &str) -> Group {
        Group {
            kind: "github".into(),
            key: key.into(),
            title: key.into(),
        }
    }

    fn old_list_labels(conn: &Connection) -> DbResult<Vec<LabelSummary>> {
        let mut stmt = conn.prepare(
            "WITH names AS (SELECT name FROM gmail_labels UNION SELECT label FROM thread_labels)
             SELECT n.name, COUNT(t.gm_thrid), COALESCE(SUM(t.unread_count > 0), 0)
             FROM names n
             LEFT JOIN thread_labels tl ON tl.label = n.name
             LEFT JOIN threads t ON t.gm_thrid = tl.gm_thrid AND t.trashed_at IS NULL
             GROUP BY n.name ORDER BY n.name COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(LabelSummary {
                name: r.get(0)?,
                threads: r.get(1)?,
                unread_threads: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    #[test]
    fn list_labels_matches_old() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            upsert_message(
                c,
                &msg(1, 10, "a@x.com", "a", &["Zed", "alpha"]),
                Container::Feed,
            )?;
            upsert_message(
                c,
                &msg(2, 20, "a@x.com", "b", &["Alpha", "Zed"]),
                Container::Feed,
            )?;
            upsert_message(c, &msg(3, 30, "a@x.com", "c", &["Gone"]), Container::Feed)?;
            for t in [10, 20, 30] {
                refresh_thread_labels(c, t)?;
            }
            crate::db::trash::trash(c, 30)?;
            c.execute(
                "INSERT INTO gmail_labels (name, updated_at) VALUES ('Empty', 0)",
                [],
            )?;
            let new = list_labels(c)?;
            assert_eq!(new, old_list_labels(c)?);
            assert!(new.iter().any(|l| l.name == "Gone" && l.threads == 0));
            assert!(new.iter().any(|l| l.name == "Empty" && l.threads == 0));
            let p: Vec<String> = c
                .prepare(
                    "EXPLAIN QUERY PLAN SELECT tl.label, COUNT(*) FROM thread_labels tl
                     JOIN threads t ON t.gm_thrid = tl.gm_thrid
                     WHERE t.trashed_at IS NULL GROUP BY tl.label",
                )?
                .query_map([], |r| r.get::<_, String>(3))?
                .collect::<Result<_, _>>()?;
            assert!(p.join("|").contains("idx_thread_labels_cover"), "{p:?}");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn groups_list_and_threads() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            upsert_message(c, &msg(1, 10, "n@github.com", "a", &[]), Container::Feed)?;
            upsert_message(c, &msg(2, 20, "n@github.com", "b", &[]), Container::Feed)?;
            upsert_message(c, &msg(3, 30, "n@github.com", "c", &[]), Container::Done)?;
            upsert_message(c, &msg(4, 40, "x@y.com", "d", &[]), Container::Feed)?;
            for id in [10, 20, 30] {
                assert!(set_group(c, id, Some(&group("github:o/r")))?);
            }
            assert!(!set_group(c, 10, Some(&group("github:o/r")))?, "unchanged");
            set_needs_action(c, 20, true)?;
            let gs = list_groups(c, None)?;
            assert_eq!(gs.len(), 1);
            assert_eq!(
                (
                    gs[0].threads,
                    gs[0].unread_threads,
                    gs[0].needs_action,
                    gs[0].latest_at
                ),
                (2, 2, 1, 20)
            );
            assert_eq!(list_groups(c, Some(Container::Done))?[0].threads, 1);
            let ts = group_threads(c, "github:o/r", None, 10)?;
            assert_eq!(
                ts.iter().map(|t| t.thread.gm_thrid).collect::<Vec<_>>(),
                vec![20, 10]
            );
            assert_eq!(ts[0].group.as_ref().unwrap().key, "github:o/r");
            assert!(ts[0].needs_action);
            assert_eq!(
                group_thread_ids(c, "github:o/r", Some(Container::Done))?,
                vec![30]
            );
            assert_eq!(needs_action_threads(c, 10)?.len(), 1);
            assert!(thread_info(c, 40)?.unwrap().group.is_none());
            assert!(set_group(c, 10, None)?);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn labels_tracked_per_thread() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            upsert_message(
                c,
                &msg(1, 10, "a@x.com", "s", &["\\Inbox", "c/feed", "Work"]),
                Container::Feed,
            )?;
            upsert_message(
                c,
                &msg(2, 10, "a@x.com", "s", &["Gesch\u{e4}ft"]),
                Container::Feed,
            )?;
            assert_eq!(thread_labels(c, 10)?, vec!["Gesch\u{e4}ft", "Work"]);
            replace_gmail_labels(c, &["Work".into(), "Empty".into(), "c/feed".into()])?;
            assert!(gmail_label_exists(c, "Empty")? && !gmail_label_exists(c, "c/feed")?);
            let ls = list_labels(c)?;
            let names: Vec<_> = ls.iter().map(|l| (l.name.as_str(), l.threads)).collect();
            assert_eq!(names, vec![("Empty", 0), ("Gesch\u{e4}ft", 1), ("Work", 1)]);
            assert_eq!(
                label_threads(c, "Work", 10)?[0].labels,
                vec!["Gesch\u{e4}ft", "Work"]
            );
            // Gmail-side change via flag refresh updates thread labels.
            threads::update_message_flags(c, 1, &["Other".into()], true)?;
            assert_eq!(thread_labels(c, 10)?, vec!["Gesch\u{e4}ft", "Other"]);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn effects_apply_locally_and_emit_ops() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            upsert_message(
                c,
                &msg(1, 10, "a@x.com", "s", &["\\Inbox", "Old"]),
                Container::Feed,
            )?;
            upsert_message(
                c,
                &msg(2, 10, "a@x.com", "s", &["\\Inbox"]),
                Container::Feed,
            )?;
            let e = Effects {
                add_labels: vec!["New".into(), "\\Starred".into()],
                remove_labels: vec!["Old".into()],
                container: Some(Container::Done),
                mark_read: true,
                needs_action: Some(true),
                ..Effects::default()
            };
            let a = apply_effects(c, 10, &e)?.unwrap();
            assert!(a.container_changed);
            assert_eq!(
                a.ops[0],
                GmailOp::Labels {
                    gm_thrid: Some(10),
                    uids: vec![1, 2],
                    add: vec!["New".into()],
                    remove: vec!["Old".into()]
                }
            );
            let GmailOp::Labels { add, remove, .. } = &a.ops[1] else {
                panic!()
            };
            assert!(add.is_empty() && remove.contains(&"\\Inbox".to_string()));
            assert_eq!(
                a.ops[2],
                GmailOp::Flags {
                    uids: vec![1, 2],
                    add: vec!["\\Seen".into()],
                    remove: vec![]
                }
            );
            let info = thread_info(c, 10)?.unwrap();
            assert_eq!(info.thread.container, "done");
            assert_eq!((info.thread.unread_count, info.needs_action), (0, true));
            assert_eq!(info.labels, vec!["New"]);
            // Idempotent second run: no container / flag ops.
            let a = apply_effects(c, 10, &e)?.unwrap();
            assert!(!a.container_changed && a.ops.len() == 1);
            assert!(apply_effects(c, 999, &e)?.is_none());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn merges_ops() {
        let l = |t: i64, u: Vec<u32>| GmailOp::Labels {
            gm_thrid: Some(t),
            uids: u,
            add: vec!["A".into()],
            remove: vec![],
        };
        let f = |u: Vec<u32>| GmailOp::Flags {
            uids: u,
            add: vec!["\\Seen".into()],
            remove: vec![],
        };
        let out = merge_ops(vec![
            l(1, vec![3, 1]),
            f(vec![2]),
            l(2, vec![2, 1]),
            f(vec![5]),
        ]);
        assert_eq!(
            out,
            vec![
                GmailOp::Labels {
                    gm_thrid: None,
                    uids: vec![1, 2, 3],
                    add: vec!["A".into()],
                    remove: vec![]
                },
                f(vec![2, 5])
            ]
        );
    }

    #[test]
    fn recompute_and_backfill() {
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        db.with_conn(|c| {
            let mut gh = msg(
                1,
                10,
                "notifications@github.com",
                "[o/r] PR (#1)",
                &["\\Inbox", "Work"],
            );
            gh.body_text = "@ann requested your review on this pull request".into();
            upsert_message(c, &gh, Container::Feed)?;
            // My own reply is newer: ignored for grouping.
            upsert_message(
                c,
                &msg(2, 10, "me@gmail.com", "Re: x", &[]),
                Container::Feed,
            )?;
            upsert_message(
                c,
                &msg(3, 20, "friend@home.org", "Dinner", &[]),
                Container::NeedsAnswer,
            )?;
            upsert_message(
                c,
                &msg(4, 30, "news@letter.com", "Weekly", &[]),
                Container::Feed,
            )?;
            // Simulate a pre-004 row: labels table empty.
            c.execute("DELETE FROM thread_labels", [])?;
            assert_eq!(backfill(c, &cfg)?, 1);
            assert_eq!(backfill(c, &cfg)?, 0, "runs once");
            assert!(thread_info(c, 10)?.unwrap().needs_action);
            assert_eq!(thread_labels(c, 10)?, vec!["Work"]);
            assert_eq!(recompute_groups(c, &cfg)?, 2);
            assert_eq!(
                thread_info(c, 10)?.unwrap().group.unwrap().key,
                "github:o/r"
            );
            assert!(thread_info(c, 20)?.unwrap().group.is_none());
            // Legacy feed row without headers → bulk by domain.
            assert_eq!(
                thread_info(c, 30)?.unwrap().group.unwrap().key,
                "domain:letter.com"
            );
            assert_eq!(recompute_groups(c, &cfg)?, 0);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn dev_flag_survives_recompute_and_lists_in_order() {
        let db = Db::open_in_memory().unwrap();
        let cfg = cfg();
        db.with_conn(|c| {
            // 10: GitHub (needs you, older); 20: CI; 30: personal moved to Dev by hand;
            // 40: GitHub in done; 50: personal; 60: GitHub, newest.
            upsert_message(
                c,
                &msg(1, 10, "n@github.com", "[o/a] PR (#1)", &[]),
                Container::Feed,
            )?;
            upsert_message(
                c,
                &msg(2, 20, "b@circleci.com", "Failed: o/b #3", &[]),
                Container::Feed,
            )?;
            upsert_message(
                c,
                &msg(3, 30, "friend@home.org", "Repo", &[]),
                Container::Feed,
            )?;
            upsert_message(
                c,
                &msg(4, 40, "n@github.com", "[o/a] old (#2)", &[]),
                Container::Done,
            )?;
            upsert_message(
                c,
                &msg(5, 50, "friend@home.org", "Dinner", &[]),
                Container::Feed,
            )?;
            upsert_message(
                c,
                &msg(6, 60, "n@github.com", "[o/c] new (#9)", &[]),
                Container::Feed,
            )?;
            set_needs_action(c, 10, true)?;
            assert!(set_dev_manual(c, 30)?);
            assert!(!set_dev_manual(c, 30)?);
            assert_eq!(
                recompute_groups(c, &cfg)?,
                6,
                "legacy feed rows also get a bulk stack"
            );
            assert_eq!(recompute_groups(c, &cfg)?, 0);
            let ids = |v: Vec<ThreadInfo>| v.iter().map(|t| t.thread.gm_thrid).collect::<Vec<_>>();
            // Needs-action first, then newest first; done excluded; personal stays out.
            assert_eq!(ids(dev_threads(c, 10)?), vec![10, 60, 30, 20]);
            let keys: Vec<_> = dev_stacks(c)?
                .into_iter()
                .map(|g| (g.key, g.needs_action))
                .collect();
            assert_eq!(
                keys,
                vec![
                    ("github:o/a".to_string(), 1),
                    ("github:o/c".to_string(), 0),
                    ("domain:home.org".to_string(), 0),
                    ("circleci:o/b".to_string(), 0),
                ]
            );
            assert_eq!(dev_attention(c)?, (4, 4));
            // A manual flag survives; a detected one follows the mail.
            c.execute(
                "UPDATE messages SET from_addr = 'x@y.org' WHERE gm_thrid IN (30, 20)",
                [],
            )?;
            recompute_groups(c, &cfg)?;
            assert_eq!(ids(dev_threads(c, 10)?), vec![10, 60, 30]);
            // Disabled: nothing is detected, manual stays.
            let off = Config::from_toml_str(
                "[gmail]\nusername = \"me@gmail.com\"\n[dev]\nenabled = false\n",
            )
            .unwrap();
            recompute_groups(c, &off)?;
            assert_eq!(ids(dev_threads(c, 10)?), vec![30]);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn move_to_dev_effect_labels_once() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            upsert_message(
                c,
                &msg(1, 10, "a@x.com", "s", &["\\Inbox"]),
                Container::Feed,
            )?;
            let e = Effects {
                dev: true,
                ..Effects::default()
            }
            .with_dev_label("Dev");
            let a = apply_effects(c, 10, &e)?.unwrap();
            assert_eq!(
                a.ops,
                vec![GmailOp::Labels {
                    gm_thrid: Some(10),
                    uids: vec![1],
                    add: vec!["Dev".into()],
                    remove: vec![]
                }]
            );
            assert_eq!(thread_labels(c, 10)?, vec!["Dev"]);
            assert!(dev_threads(c, 10)?.len() == 1);
            // Already labelled: no second STORE.
            assert!(apply_effects(c, 10, &e)?.unwrap().ops.is_empty());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn spam_snapshot() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let row = |id: i64, at: i64| SpamRow {
                gm_msgid: id,
                gm_thrid: id,
                uid: id as u32,
                uid_validity: 7,
                from_addr: "s@spam.biz".into(),
                from_name: String::new(),
                subject: "Win".into(),
                snippet: "x".into(),
                received_at: at,
            };
            replace_spam(c, &[row(1, 100), row(2, 200)])?;
            assert_eq!(
                list_spam(c)?.iter().map(|r| r.gm_msgid).collect::<Vec<_>>(),
                vec![2, 1]
            );
            replace_spam(c, &[row(3, 50)])?;
            assert_eq!(list_spam(c)?.len(), 1);
            assert_eq!(get_spam(c, 3)?.unwrap().uid_validity, 7);
            assert!(delete_spam(c, 3)? && !delete_spam(c, 3)?);
            // Spam never shows up as a thread.
            assert!(threads::get_thread(c, 3)?.is_none());
            Ok(())
        })
        .unwrap();
    }
}
