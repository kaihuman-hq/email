//! Projects (docs/plans/projects-plan.md): project `Acme` = Gmail user label `Projects/Acme`.
//! There is no table of truth: the list is the `gmail_labels` rows with the prefix plus labels
//! seen in `thread_labels`. Local changes run in one transaction with their Gmail mirror (an
//! `imap_queue` STORE row or an `imap_jobs` label job), like every other label change.

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::imap_jobs::{self, Job};
use super::{DbError, DbResult, imap_queue, now_unix, workflow as wf};

/// Label prefix of every project.
pub const PROJECT_PREFIX: &str = "Projects/";
/// The parent label (never shown, never deleted).
pub const PARENT: &str = "Projects";
/// Longest project name (Gmail allows ~225 for the whole label).
pub const MAX_NAME: usize = 60;
/// Pending rows whose sent copy never arrived are dropped after this many seconds.
pub const PENDING_MAX_AGE: i64 = 30 * 86_400;

/// Why a project change was refused.
#[derive(Debug, thiserror::Error)]
pub enum ProjectError {
    #[error("{0}")]
    Invalid(String),
    #[error("a project or label with that name exists")]
    Exists,
    #[error("no such project")]
    NotFound,
    #[error("made in Gmail as a nested label; rename or delete it there")]
    ReadOnly,
    #[error(transparent)]
    Db(#[from] DbError),
}

impl From<rusqlite::Error> for ProjectError {
    fn from(e: rusqlite::Error) -> Self {
        ProjectError::Db(e.into())
    }
}

pub type ProjectResult<T> = Result<T, ProjectError>;

/// True for the parent label and every label under it.
pub fn is_project(label: &str) -> bool {
    crate::imap::labels::is_project(label)
}

/// Checked, trimmed name (pure): 1-60 chars, no `/`, no leading `\`, not `.` / `..`, no
/// control characters.
pub fn valid_name(raw: &str) -> Result<String, String> {
    let n = raw.trim();
    if n.is_empty() {
        return Err("Name is empty".into());
    }
    if n.chars().count() > MAX_NAME {
        return Err(format!("Name is longer than {MAX_NAME} characters"));
    }
    if n.contains('/') {
        return Err("Name must not contain /".into());
    }
    if n.starts_with('\\') {
        return Err("Name must not start with \\".into());
    }
    if n == "." || n == ".." {
        return Err("Name must not be . or ..".into());
    }
    if n.chars().any(char::is_control) {
        return Err("Name must be one line".into());
    }
    Ok(n.to_string())
}

/// `Acme` -> `Projects/Acme`.
pub fn label_of(name: &str) -> String {
    format!("{PROJECT_PREFIX}{name}")
}

/// `Projects/Acme` -> `Acme` (None for other labels and the parent).
pub fn name_of(label: &str) -> Option<&str> {
    label.strip_prefix(PROJECT_PREFIX).filter(|n| !n.is_empty())
}

/// Rename / delete are offered for flat names only (`A/B` was made in Gmail).
pub fn editable(name: &str) -> bool {
    !name.contains('/')
}

/// Hue 0-359 derived from the name (stable across runs).
pub fn derived_hue(name: &str) -> i64 {
    let mut h: u32 = 2166136261;
    for b in name.to_lowercase().bytes() {
        h ^= u32::from(b);
        h = h.wrapping_mul(16777619);
    }
    i64::from(h % 360)
}

/// `project:` operator value for a name: lower case, spaces as `-`.
pub fn slug(name: &str) -> String {
    name.to_lowercase().replace(' ', "-")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectSummary {
    pub name: String,
    pub label: String,
    pub threads: i64,
    pub unread_threads: i64,
    pub last_at: Option<i64>,
    pub contacts: i64,
    pub hue: i64,
    pub editable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectContact {
    pub addr: String,
    pub name: String,
    /// Mails I sent to them in the project.
    pub sent: i64,
    /// Mails from them in the project.
    pub recv: i64,
    pub last_at: i64,
    pub mine: bool,
}

/// Every project label (full labels), sorted case-insensitively by name.
pub fn labels(conn: &Connection) -> DbResult<Vec<String>> {
    let mut st = conn.prepare_cached(
        "SELECT name FROM gmail_labels WHERE name LIKE 'Projects/_%'
         UNION SELECT DISTINCT label FROM thread_labels WHERE label LIKE 'Projects/_%'",
    )?;
    let mut out: Vec<String> = st
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        // LIKE is case-insensitive in SQLite: keep the exact prefix only.
        .filter(|l| name_of(l).is_some())
        .collect();
    sort_labels(&mut out);
    Ok(out)
}

fn sort_labels(v: &mut [String]) {
    v.sort_by(|a, b| {
        a.to_lowercase()
            .cmp(&b.to_lowercase())
            .then_with(|| a.cmp(b))
    });
}

/// Project names, sorted.
pub fn names(conn: &Connection) -> DbResult<Vec<String>> {
    Ok(labels(conn)?
        .iter()
        .filter_map(|l| name_of(l).map(str::to_string))
        .collect())
}

/// The stored name equal to `name` ignoring case (None when unknown).
pub fn find(conn: &Connection, name: &str) -> DbResult<Option<String>> {
    let want = name.trim().to_lowercase();
    Ok(names(conn)?.into_iter().find(|n| n.to_lowercase() == want))
}

/// True when any user label (project or not) equals `label` ignoring case.
fn label_taken(conn: &Connection, label: &str) -> DbResult<bool> {
    let want = label.to_lowercase();
    let mut st = conn.prepare_cached(
        "SELECT name FROM gmail_labels UNION SELECT DISTINCT label FROM thread_labels",
    )?;
    let all: Vec<String> = st.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    Ok(all.iter().any(|l| l.to_lowercase() == want))
}

/// Projects of a thread (names, sorted).
pub fn thread_projects(conn: &Connection, gm_thrid: i64) -> DbResult<Vec<String>> {
    let mut st = conn.prepare_cached(
        "SELECT label FROM thread_labels WHERE gm_thrid = ?1 AND label LIKE 'Projects/_%'",
    )?;
    let mut out: Vec<String> = st
        .query_map([gm_thrid], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?
        .iter()
        .filter_map(|l| name_of(l).map(str::to_string))
        .collect();
    sort_labels(&mut out);
    Ok(out)
}

fn hue_of(conn: &Connection, label: &str, name: &str) -> DbResult<i64> {
    let h: Option<Option<i64>> = conn
        .query_row(
            "SELECT hue FROM project_meta WHERE label = ?1",
            [label],
            |r| r.get(0),
        )
        .optional()?;
    Ok(h.flatten().unwrap_or_else(|| derived_hue(name)))
}

/// Summary of one project (None when unknown).
pub fn summary(conn: &Connection, name: &str, me: &[String]) -> DbResult<Option<ProjectSummary>> {
    let Some(name) = find(conn, name)? else {
        return Ok(None);
    };
    Ok(Some(summary_of(conn, &name, me)?))
}

fn summary_of(conn: &Connection, name: &str, me: &[String]) -> DbResult<ProjectSummary> {
    let label = label_of(name);
    let (threads, unread, last): (i64, i64, Option<i64>) = conn.query_row(
        "SELECT COUNT(*), COALESCE(SUM(t.unread_count > 0), 0), MAX(t.last_message_at)
         FROM thread_labels tl JOIN threads t ON t.gm_thrid = tl.gm_thrid
         WHERE tl.label = ?1 AND t.trashed_at IS NULL",
        [&label],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let contacts = contacts(conn, &label, me)?.len() as i64;
    Ok(ProjectSummary {
        hue: hue_of(conn, &label, name)?,
        editable: editable(name),
        name: name.to_string(),
        label,
        threads,
        unread_threads: unread,
        last_at: last,
        contacts,
    })
}

/// Every project with counts, sorted by name.
pub fn list(conn: &Connection, me: &[String]) -> DbResult<Vec<ProjectSummary>> {
    names(conn)?
        .iter()
        .map(|n| summary_of(conn, n, me))
        .collect()
}

/// People of a project (`label` = full label): senders and To / Cc of its live threads'
/// messages, grouped by address; own addresses flagged `mine`. Sorted by mail count, then
/// newest.
pub fn contacts(conn: &Connection, label: &str, me: &[String]) -> DbResult<Vec<ProjectContact>> {
    let me: Vec<String> = me.iter().map(|a| a.to_lowercase()).collect();
    let is_me = |a: &str| me.iter().any(|m| m == a);
    let mut by: HashMap<String, ProjectContact> = HashMap::new();
    const THREADS: &str = "SELECT tl.gm_thrid FROM thread_labels tl JOIN threads t
        ON t.gm_thrid = tl.gm_thrid WHERE tl.label = ?1 AND t.trashed_at IS NULL";
    // Senders.
    let mut st = conn.prepare_cached(&format!(
        "SELECT lower(from_addr), from_name, received_at FROM messages
         WHERE gm_thrid IN ({THREADS}) AND from_addr != ''"
    ))?;
    let senders: Vec<(String, String, i64)> = st
        .query_map([label], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    for (addr, name, at) in senders {
        let c = entry(&mut by, &addr, is_me(&addr));
        c.recv += 1;
        bump(c, &name, at);
    }
    // Recipients (To / Cc parsed by the `stats_rcpt` view).
    let mut st = conn.prepare_cached(&format!(
        "SELECT r.email, r.name, r.received_at, lower(m.from_addr) FROM stats_rcpt r
         JOIN messages m ON m.id = r.id WHERE m.gm_thrid IN ({THREADS})"
    ))?;
    let rcpts: Vec<(String, String, i64, String)> = st
        .query_map([label], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<Result<_, _>>()?;
    for (addr, name, at, from) in rcpts {
        let from_me = is_me(&from);
        let c = entry(&mut by, &addr, is_me(&addr));
        if from_me {
            c.sent += 1;
        }
        bump(c, &name, at);
    }
    let mut out: Vec<ProjectContact> = by.into_values().collect();
    out.sort_by(|a, b| {
        (b.sent + b.recv)
            .cmp(&(a.sent + a.recv))
            .then(b.last_at.cmp(&a.last_at))
            .then_with(|| a.addr.cmp(&b.addr))
    });
    Ok(out)
}

/// One attachment sent or received in a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectFile {
    pub gm_msgid: i64,
    /// Download index (`/messages/{gm_msgid}/attachments/{idx}`).
    pub idx: usize,
    pub filename: String,
    pub content_type: Option<String>,
    pub size: Option<u64>,
    /// `messages.received_at`.
    pub at: i64,
    pub gm_thrid: i64,
    pub subject: String,
    pub from_name: String,
    pub from_addr: String,
    pub mine: bool,
}

/// Attachment rows of the messages in the label's live threads.
const FILES_FROM: &str = "FROM message_attachments ma
    JOIN messages m ON m.gm_msgid = ma.gm_msgid
    WHERE m.gm_thrid IN (SELECT tl.gm_thrid FROM thread_labels tl JOIN threads t
        ON t.gm_thrid = tl.gm_thrid WHERE tl.label = ?1 AND t.trashed_at IS NULL)";

/// Number of files of a project (`label` = full label).
pub fn file_count(conn: &Connection, label: &str) -> DbResult<i64> {
    Ok(
        conn.query_row(&format!("SELECT COUNT(*) {FILES_FROM}"), [label], |r| {
            r.get(0)
        })?,
    )
}

/// Files of a project, newest message first, a message's files in download order.
pub fn files(
    conn: &Connection,
    label: &str,
    me: &[String],
    offset: usize,
    limit: usize,
) -> DbResult<Vec<ProjectFile>> {
    // A NULL `idx` (rows from before migration 020) is the position within the message, as in
    // `attachments::for_messages`.
    let mut st = conn.prepare_cached(&format!(
        "SELECT ma.gm_msgid,
             COALESCE(ma.idx, (SELECT COUNT(*) FROM message_attachments x
                 WHERE x.gm_msgid = ma.gm_msgid AND x.rowid < ma.rowid)),
             ma.filename, ma.content_type, ma.size, m.received_at, m.gm_thrid, m.subject,
             m.from_name, m.from_addr
         {FILES_FROM}
         ORDER BY m.received_at DESC, m.gm_msgid DESC, COALESCE(ma.idx, 0), ma.rowid
         LIMIT ?2 OFFSET ?3"
    ))?;
    let rows = st.query_map(params![label, limit as i64, offset as i64], |r| {
        let from_addr: String = r.get(9)?;
        Ok(ProjectFile {
            gm_msgid: r.get(0)?,
            idx: r.get::<_, i64>(1)? as usize,
            filename: r.get(2)?,
            content_type: r.get(3)?,
            size: r.get::<_, Option<i64>>(4)?.map(|n| n as u64),
            at: r.get(5)?,
            gm_thrid: r.get(6)?,
            subject: r.get(7)?,
            from_name: r.get(8)?,
            mine: me.iter().any(|a| a.eq_ignore_ascii_case(&from_addr)),
            from_addr,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn entry<'a>(
    by: &'a mut HashMap<String, ProjectContact>,
    addr: &str,
    mine: bool,
) -> &'a mut ProjectContact {
    by.entry(addr.to_string())
        .or_insert_with(|| ProjectContact {
            addr: addr.to_string(),
            name: String::new(),
            sent: 0,
            recv: 0,
            last_at: 0,
            mine,
        })
}

fn bump(c: &mut ProjectContact, name: &str, at: i64) {
    if at >= c.last_at {
        c.last_at = at;
        if !name.trim().is_empty() {
            c.name = name.trim().to_string();
        }
    } else if c.name.is_empty() && !name.trim().is_empty() {
        c.name = name.trim().to_string();
    }
}

// ---- changes ---------------------------------------------------------------------------

/// Create project `raw` locally and queue `CREATE` in Gmail. Returns the name.
pub fn create(conn: &Connection, raw: &str, now: i64) -> ProjectResult<String> {
    let name = valid_name(raw).map_err(ProjectError::Invalid)?;
    let label = label_of(&name);
    if label_taken(conn, &label)? {
        return Err(ProjectError::Exists);
    }
    wf::add_gmail_label(conn, &label)?;
    conn.execute(
        "INSERT OR IGNORE INTO project_meta (label, created_at) VALUES (?1, ?2)",
        params![label, now],
    )?;
    imap_jobs::put(conn, &Job::CreateLabel { label }, None, now)?;
    Ok(name)
}

/// The stored name for `raw`, creating the project when `create` is set.
pub fn resolve(
    conn: &Connection,
    raw: &str,
    create_missing: bool,
    now: i64,
) -> ProjectResult<String> {
    if let Some(n) = find(conn, raw)? {
        return Ok(n);
    }
    if create_missing {
        create(conn, raw, now)
    } else {
        Err(ProjectError::NotFound)
    }
}

/// Rename project `from` to `to` (both names). Local tables, queued STORE rows and pending
/// compose rows are rewritten; Gmail gets one `RENAME`. Call inside a transaction.
pub fn rename(conn: &Connection, from: &str, to: &str, now: i64) -> ProjectResult<String> {
    let from = find(conn, from)?.ok_or(ProjectError::NotFound)?;
    if !editable(&from) {
        return Err(ProjectError::ReadOnly);
    }
    let to = valid_name(to).map_err(ProjectError::Invalid)?;
    let (old, new) = (label_of(&from), label_of(&to));
    if old == new {
        return Ok(to);
    }
    // A change of case only is allowed; any other existing label is a collision.
    if old.to_lowercase() != new.to_lowercase() && label_taken(conn, &new)? {
        return Err(ProjectError::Exists);
    }
    conn.execute(
        "UPDATE gmail_labels SET name = ?2, updated_at = ?3 WHERE name = ?1",
        params![old, new, now],
    )?;
    wf::add_gmail_label(conn, &new)?;
    conn.execute(
        "UPDATE thread_labels SET label = ?2 WHERE label = ?1",
        params![old, new],
    )?;
    rewrite_message_labels(conn, &old, Some(&new))?;
    rewrite_queue(conn, &old, Some(&new))?;
    conn.execute(
        "UPDATE project_pending SET label = ?2 WHERE label = ?1",
        params![old, new],
    )?;
    conn.execute(
        "INSERT OR REPLACE INTO project_meta (label, hue, created_at)
         SELECT ?2, hue, created_at FROM project_meta WHERE label = ?1",
        params![old, new],
    )?;
    conn.execute("DELETE FROM project_meta WHERE label = ?1", [&old])?;
    // Not yet created in Gmail: create it under the new name instead.
    let create_key = Job::CreateLabel { label: old.clone() }.key();
    if imap_jobs::get(conn, &create_key)?.is_some() {
        imap_jobs::remove(conn, &create_key)?;
        imap_jobs::put(conn, &Job::CreateLabel { label: new }, None, now)?;
    } else {
        imap_jobs::put(conn, &Job::RenameLabel { from: old, to: new }, None, now)?;
    }
    Ok(to)
}

/// Delete project `name` locally (label off every message; mail stays) and queue `DELETE` in
/// Gmail. Returns the number of live threads that carried it. Call inside a transaction.
pub fn delete(conn: &Connection, name: &str, now: i64) -> ProjectResult<i64> {
    let name = find(conn, name)?.ok_or(ProjectError::NotFound)?;
    if !editable(&name) {
        return Err(ProjectError::ReadOnly);
    }
    let label = label_of(&name);
    let threads: i64 = conn.query_row(
        "SELECT COUNT(*) FROM thread_labels tl JOIN threads t ON t.gm_thrid = tl.gm_thrid
         WHERE tl.label = ?1 AND t.trashed_at IS NULL",
        [&label],
        |r| r.get(0),
    )?;
    conn.execute("DELETE FROM gmail_labels WHERE name = ?1", [&label])?;
    conn.execute("DELETE FROM thread_labels WHERE label = ?1", [&label])?;
    rewrite_message_labels(conn, &label, None)?;
    rewrite_queue(conn, &label, None)?;
    conn.execute("DELETE FROM project_pending WHERE label = ?1", [&label])?;
    conn.execute("DELETE FROM project_meta WHERE label = ?1", [&label])?;
    let create_key = Job::CreateLabel {
        label: label.clone(),
    }
    .key();
    if imap_jobs::get(conn, &create_key)?.is_some() {
        // Never reached Gmail (no STORE can have run before the CREATE job).
        imap_jobs::remove(conn, &create_key)?;
    } else {
        imap_jobs::put(conn, &Job::DeleteLabel { label }, None, now)?;
    }
    Ok(threads)
}

/// Replace (`Some`) or drop (`None`) `old` in every message's `labels_json`.
fn rewrite_message_labels(conn: &Connection, old: &str, new: Option<&str>) -> DbResult<()> {
    let pat = format!("%{}%", serde_json::to_string(old)?);
    let rows: Vec<(i64, String)> = conn
        .prepare("SELECT id, labels_json FROM messages WHERE labels_json LIKE ?1")?
        .query_map([pat], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    for (id, json) in rows {
        let labels: Vec<String> = serde_json::from_str(&json).unwrap_or_default();
        let mut out: Vec<String> = Vec::with_capacity(labels.len());
        for l in labels {
            let l = if l == old {
                match new {
                    Some(n) => n.to_string(),
                    None => continue,
                }
            } else {
                l
            };
            if !out.contains(&l) {
                out.push(l);
            }
        }
        conn.execute(
            "UPDATE messages SET labels_json = ?2 WHERE id = ?1",
            params![id, serde_json::to_string(&out)?],
        )?;
    }
    Ok(())
}

/// Rewrite queued label STOREs naming `old` (add / remove arrays); a row left with nothing
/// to change is dropped.
fn rewrite_queue(conn: &Connection, old: &str, new: Option<&str>) -> DbResult<()> {
    let pat = format!("%{}%", serde_json::to_string(old)?);
    let rows: Vec<(i64, String)> = conn
        .prepare("SELECT id, cmd FROM imap_queue WHERE cmd LIKE ?1")?
        .query_map([pat], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    for (id, cmd) in rows {
        let Ok(imap_queue::Op::Labels {
            uids,
            mut add,
            mut remove,
        }) = serde_json::from_str::<imap_queue::Op>(&cmd)
        else {
            continue;
        };
        for v in [&mut add, &mut remove] {
            let had = v.iter().any(|l| l == old);
            v.retain(|l| l != old);
            if had
                && let Some(n) = new
                && !v.iter().any(|l| l == n)
            {
                v.push(n.to_string());
            }
        }
        if add.is_empty() && remove.is_empty() {
            conn.execute("DELETE FROM imap_queue WHERE id = ?1", [id])?;
        } else {
            let op = imap_queue::Op::Labels { uids, add, remove };
            conn.execute(
                "UPDATE imap_queue SET cmd = ?2 WHERE id = ?1",
                params![id, serde_json::to_string(&op)?],
            )?;
        }
    }
    Ok(())
}

/// Add (`add`) or remove project `name` (stored name) on every message of a thread, locally
/// and as one whole-thread `imap_queue` row. `false` when nothing changed (already so) or the
/// thread is unknown.
pub fn set_thread(
    conn: &Connection,
    gm_thrid: i64,
    name: &str,
    add: bool,
    now: i64,
) -> DbResult<bool> {
    if super::threads::get_thread(conn, gm_thrid)?.is_none() {
        return Ok(false);
    }
    let label = label_of(name);
    let has = wf::thread_labels(conn, gm_thrid)?.contains(&label);
    if has == add {
        return Ok(false);
    }
    let e = crate::workflow::smart::Effects {
        add_labels: if add { vec![label.clone()] } else { vec![] },
        remove_labels: if add { vec![] } else { vec![label] },
        ..Default::default()
    };
    if let Some(applied) = wf::apply_effects(conn, gm_thrid, &e)? {
        for op in applied.ops {
            // Whole-thread row: later-stored messages are resolved when it runs.
            let op = match op {
                wf::GmailOp::Labels {
                    gm_thrid,
                    add,
                    remove,
                    ..
                } => wf::GmailOp::Labels {
                    gm_thrid,
                    uids: Vec::new(),
                    add,
                    remove,
                },
                o => o,
            };
            imap_queue::push_gmail_op(conn, op, now)?;
        }
    }
    Ok(true)
}

// ---- compose -> project ------------------------------------------------------------------

/// Remember the project of an outgoing mail (`label` = full label).
pub fn add_pending(
    conn: &Connection,
    message_id: &str,
    outbox_id: &str,
    label: &str,
    now: i64,
) -> DbResult<()> {
    conn.execute(
        "INSERT OR REPLACE INTO project_pending (message_id, outbox_id, label, created_at)
         VALUES (?1, ?2, ?3, ?4)",
        params![message_id, outbox_id, label, now],
    )?;
    Ok(())
}

/// The pending project label of an outbox row.
pub fn pending_for_outbox(conn: &Connection, outbox_id: &str) -> DbResult<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT label FROM project_pending WHERE outbox_id = ?1",
            [outbox_id],
            |r| r.get(0),
        )
        .optional()?)
}

/// Undo / cancel / discard: forget the outbox row's project.
pub fn drop_pending_for_outbox(conn: &Connection, outbox_id: &str) -> DbResult<()> {
    conn.execute(
        "DELETE FROM project_pending WHERE outbox_id = ?1",
        [outbox_id],
    )?;
    Ok(())
}

/// Drop pending rows older than [`PENDING_MAX_AGE`] (sent, never filed). Returns the count.
pub fn prune_pending(conn: &Connection, now: i64) -> DbResult<usize> {
    Ok(conn.execute(
        "DELETE FROM project_pending WHERE created_at < ?1",
        [now - PENDING_MAX_AGE],
    )?)
}

/// Ingest hook: the message with `message_id` (header, with `<>`) is the sent copy of a mail
/// with a project. Label its thread (locally + queue row) and drop the pending row. Call in the
/// message's savepoint, after the upsert. `true` when a pending row matched.
pub fn apply_at_ingest(conn: &Connection, gm_thrid: i64, message_id: &str) -> DbResult<bool> {
    if message_id.is_empty() {
        return Ok(false);
    }
    let label: Option<String> = conn
        .query_row(
            "SELECT label FROM project_pending WHERE message_id = ?1",
            [message_id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(label) = label else {
        return Ok(false);
    };
    if let Some(name) = name_of(&label) {
        set_thread(conn, gm_thrid, name, true, now_unix())?;
    }
    conn.execute(
        "DELETE FROM project_pending WHERE message_id = ?1",
        [message_id],
    )?;
    Ok(true)
}

/// Provider success of outbox row `outbox_id`: a reply to a stored message labels that thread
/// at once (the pending row stays until the sent copy is ingested). Returns the thread.
pub fn apply_on_sent(conn: &Connection, outbox_id: &str) -> DbResult<Option<i64>> {
    let Some(label) = pending_for_outbox(conn, outbox_id)? else {
        return Ok(None);
    };
    let Some(row) = super::outbox::get(conn, outbox_id)? else {
        return Ok(None);
    };
    let email: crate::sender::OutgoingEmail = match serde_json::from_str(&row.payload_json) {
        Ok(e) => e,
        Err(_) => return Ok(None),
    };
    let parents: Vec<String> = email
        .in_reply_to
        .iter()
        .chain(email.references.iter().rev())
        .cloned()
        .collect();
    for p in parents {
        let t: Option<i64> = conn
            .query_row(
                "SELECT gm_thrid FROM messages WHERE message_id_header = ?1 LIMIT 1",
                [&p],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(t) = t {
            if let Some(name) = name_of(&label) {
                set_thread(conn, t, name, true, now_unix())?;
            }
            return Ok(Some(t));
        }
    }
    Ok(None)
}

// ---- echo guard ------------------------------------------------------------------------------

/// Gmail's view of labels while label jobs are pending: `gone` names Gmail may still report
/// (rename source, deleted, merge source), `added` names it may not know yet.
pub fn pending_label_names(conn: &Connection) -> DbResult<(Vec<String>, Vec<String>)> {
    imap_jobs::pending_label_names(conn)
}

/// Rewrite labels Gmail reported for a message (LIST / FETCH answer) while label jobs are
/// pending: a renamed label reads as its new name, a deleted one is dropped.
pub fn guard_labels(conn: &Connection, labels: &mut Vec<String>) -> DbResult<()> {
    let jobs = imap_jobs::label_jobs(conn)?;
    if jobs.is_empty() {
        return Ok(());
    }
    let mut out: Vec<String> = Vec::with_capacity(labels.len());
    for l in labels.drain(..) {
        let mut cur = Some(l);
        for j in &jobs {
            let Some(c) = cur.as_deref() else { break };
            match j {
                Job::RenameLabel { from, to } | Job::MergeLabel { from, to } if from == c => {
                    cur = Some(to.clone());
                }
                Job::DeleteLabel { label } if label == c => cur = None,
                _ => {}
            }
        }
        if let Some(c) = cur
            && !out.contains(&c)
        {
            out.push(c);
        }
    }
    *labels = out;
    Ok(())
}

#[cfg(test)]
mod tests;
