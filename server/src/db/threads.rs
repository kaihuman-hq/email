//! Threads + messages: upserts, container queries/mutations, FTS5 search.
//!
//! IDs: Gmail's X-GM-THRID / X-GM-MSGID are u64 on the wire but stored as
//! SQLite INTEGER (i64). Convert with `as i64` / `as u64` (bit-preserving).

use std::fmt;
use std::str::FromStr;

use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, Row, params, params_from_iter};
use serde::{Deserialize, Serialize};

use super::filters::ListFilter;
use super::{DbResult, now_unix};

/// HEY-style container; 1:1 with Gmail label `c/<name>` (except `done`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Container {
    Screener,
    NeedsAnswer,
    Waiting,
    Feed,
    PaperTrail,
    Done,
}

impl Container {
    pub const ALL: [Container; 6] = [
        Container::Screener,
        Container::NeedsAnswer,
        Container::Waiting,
        Container::Feed,
        Container::PaperTrail,
        Container::Done,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Container::Screener => "screener",
            Container::NeedsAnswer => "needs-answer",
            Container::Waiting => "waiting",
            Container::Feed => "feed",
            Container::PaperTrail => "paper-trail",
            Container::Done => "done",
        }
    }

    /// Gmail label for this container; `done` has none (it means archived).
    pub fn gmail_label(self) -> Option<String> {
        (self != Container::Done).then(|| format!("c/{}", self.as_str()))
    }

    /// Container for a Gmail label like `c/feed`.
    pub fn from_gmail_label(label: &str) -> Option<Self> {
        label
            .strip_prefix("c/")
            .and_then(|s| s.parse().ok())
            .filter(|c| *c != Container::Done)
    }
}

impl fmt::Display for Container {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Container {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Container::ALL
            .into_iter()
            .find(|c| c.as_str() == s)
            .ok_or_else(|| format!("unknown container `{s}`"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ThreadRow {
    pub gm_thrid: i64,
    pub subject: String,
    pub snippet: String,
    pub last_message_at: i64,
    pub unread_count: i64,
    pub container: String,
    pub kaihuman_ref: Option<String>,
    /// Screener hint: unknown sender with `List-Unsubscribe` (suggest `feed`).
    pub suggest_feed: bool,
}

impl ThreadRow {
    pub(crate) fn from_row(r: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            gm_thrid: r.get("gm_thrid")?,
            subject: r.get("subject")?,
            snippet: r.get("snippet")?,
            last_message_at: r.get("last_message_at")?,
            unread_count: r.get("unread_count")?,
            container: r.get("container")?,
            kaihuman_ref: r.get("kaihuman_ref")?,
            suggest_feed: r.get("suggest_feed")?,
        })
    }
}

pub(crate) const THREAD_COLS: &str = "t.gm_thrid, t.subject, t.snippet, t.last_message_at, t.unread_count, t.container, t.kaihuman_ref, t.suggest_feed";

/// Message as produced by IMAP ingestion.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewMessage {
    pub gm_msgid: i64,
    pub gm_thrid: i64,
    pub imap_uid: u32,
    pub message_id_header: String,
    pub in_reply_to: Option<String>,
    pub references_header: Option<String>,
    pub from_addr: String,
    pub from_name: String,
    pub to_addrs: Vec<String>,
    pub cc_addrs: Vec<String>,
    pub subject: String,
    pub body_text: String,
    pub body_html_clean: Option<String>,
    pub labels: Vec<String>,
    pub is_read: bool,
    pub has_attachments: bool,
    pub has_ics: bool,
    pub received_at: i64,
    /// Top-level headers (lowercase names), stored as `headers_json`.
    #[serde(default)]
    pub headers: crate::workflow::Headers,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MessageRow {
    pub id: i64,
    pub gm_msgid: i64,
    pub gm_thrid: i64,
    pub imap_uid: u32,
    pub message_id_header: String,
    pub in_reply_to: Option<String>,
    pub references_header: Option<String>,
    pub from_addr: String,
    pub from_name: String,
    pub to_addrs: Vec<String>,
    pub cc_addrs: Vec<String>,
    pub subject: String,
    pub body_text: String,
    pub body_html_clean: Option<String>,
    pub labels: Vec<String>,
    pub is_read: bool,
    pub has_attachments: bool,
    pub has_ics: bool,
    pub received_at: i64,
}

pub(crate) fn json_vec(s: String) -> Vec<String> {
    serde_json::from_str(&s).unwrap_or_default()
}

impl MessageRow {
    pub(crate) fn from_row(r: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: r.get("id")?,
            gm_msgid: r.get("gm_msgid")?,
            gm_thrid: r.get("gm_thrid")?,
            imap_uid: r.get("imap_uid")?,
            message_id_header: r.get("message_id_header")?,
            in_reply_to: r.get("in_reply_to")?,
            references_header: r.get("references_header")?,
            from_addr: r.get("from_addr")?,
            from_name: r.get("from_name")?,
            to_addrs: json_vec(r.get("to_addrs")?),
            cc_addrs: json_vec(r.get("cc_addrs")?),
            subject: r.get("subject")?,
            body_text: r.get("body_text")?,
            body_html_clean: r.get("body_html_clean")?,
            labels: json_vec(r.get("labels_json")?),
            is_read: r.get("is_read")?,
            has_attachments: r.get("has_attachments")?,
            has_ics: r.get("has_ics")?,
            received_at: r.get("received_at")?,
        })
    }
}

/// Collapse whitespace and cut to ~`max` chars on a char boundary.
pub fn make_snippet(text: &str, max: usize) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match collapsed.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", &collapsed[..i]),
        None => collapsed,
    }
}

const SNIPPET_LEN: usize = 160;

/// Insert or update a message and its thread in one transaction.
///
/// A new thread starts in `initial_container`; an existing thread keeps its
/// container (callers change it explicitly via [`set_container`]).
/// Returns `true` when the message was newly inserted.
pub fn upsert_message(
    conn: &mut Connection,
    m: &NewMessage,
    initial_container: Container,
) -> DbResult<bool> {
    // A savepoint, so ingest can wrap the whole message in one transaction (v20 WP-B).
    let tx = conn.savepoint()?;
    tx.execute(
        "INSERT INTO threads (gm_thrid, subject, snippet, last_message_at, container)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(gm_thrid) DO NOTHING",
        params![
            m.gm_thrid,
            m.subject,
            make_snippet(&m.body_text, SNIPPET_LEN),
            m.received_at,
            initial_container.as_str()
        ],
    )?;
    let existed: bool = tx
        .query_row(
            "SELECT 1 FROM messages WHERE gm_msgid = ?1",
            [m.gm_msgid],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    tx.execute(
        "INSERT INTO messages (gm_msgid, gm_thrid, imap_uid, message_id_header, in_reply_to,
            references_header, from_addr, from_name, to_addrs, cc_addrs, subject, body_text,
            body_html_clean, labels_json, is_read, has_attachments, has_ics, received_at,
            headers_json)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19)
         ON CONFLICT(gm_msgid) DO UPDATE SET
            gm_thrid = excluded.gm_thrid,
            imap_uid = excluded.imap_uid,
            labels_json = excluded.labels_json,
            is_read = excluded.is_read,
            from_addr = excluded.from_addr,
            from_name = excluded.from_name,
            subject = excluded.subject,
            body_text = excluded.body_text,
            body_html_clean = excluded.body_html_clean,
            headers_json = CASE WHEN excluded.headers_json = '{}' THEN messages.headers_json
                                ELSE excluded.headers_json END",
        params![
            m.gm_msgid,
            m.gm_thrid,
            m.imap_uid,
            m.message_id_header,
            m.in_reply_to,
            m.references_header,
            m.from_addr,
            m.from_name,
            serde_json::to_string(&m.to_addrs)?,
            serde_json::to_string(&m.cc_addrs)?,
            m.subject,
            m.body_text,
            m.body_html_clean,
            serde_json::to_string(&m.labels)?,
            m.is_read,
            m.has_attachments,
            m.has_ics,
            m.received_at,
            serde_json::to_string(&m.headers)?
        ],
    )?;
    if !existed {
        super::vocab_words::add(&tx, &m.subject, &m.body_text)?;
    }
    refresh_thread(&tx, m.gm_thrid)?;
    tx.commit()?;
    Ok(!existed)
}

/// Recompute unread_count, last_message_at, snippet and subject from messages.
pub fn refresh_thread(conn: &Connection, gm_thrid: i64) -> DbResult<()> {
    let latest: Option<(i64, String, String)> = conn
        .query_row(
            "SELECT received_at, body_text, subject FROM messages
             WHERE gm_thrid = ?1 ORDER BY received_at DESC, id DESC LIMIT 1",
            [gm_thrid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((at, body, subject)) = latest else {
        return Ok(());
    };
    conn.execute(
        "UPDATE threads SET
            last_message_at = ?2,
            snippet = ?3,
            subject = CASE WHEN subject = '' THEN ?4 ELSE subject END,
            unread_count = (SELECT COUNT(*) FROM messages WHERE gm_thrid = ?1 AND is_read = 0)
         WHERE gm_thrid = ?1",
        params![gm_thrid, at, make_snippet(&body, SNIPPET_LEN), subject],
    )?;
    super::workflow::refresh_thread_labels(conn, gm_thrid)?;
    Ok(())
}

/// Update flags/labels of a known message (IMAP FETCH FLAGS changes).
pub fn update_message_flags(
    conn: &Connection,
    gm_msgid: i64,
    labels: &[String],
    is_read: bool,
) -> DbResult<bool> {
    let n = conn.execute(
        "UPDATE messages SET labels_json = ?2, is_read = ?3 WHERE gm_msgid = ?1",
        params![gm_msgid, serde_json::to_string(labels)?, is_read],
    )?;
    if n > 0 {
        let thrid: i64 = conn.query_row(
            "SELECT gm_thrid FROM messages WHERE gm_msgid = ?1",
            [gm_msgid],
            |r| r.get(0),
        )?;
        refresh_thread(conn, thrid)?;
    }
    Ok(n > 0)
}

/// True when a message with this X-GM-MSGID is stored.
pub fn message_exists(conn: &Connection, gm_msgid: i64) -> DbResult<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM messages WHERE gm_msgid = ?1",
            [gm_msgid],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

pub fn get_thread(conn: &Connection, gm_thrid: i64) -> DbResult<Option<ThreadRow>> {
    Ok(conn
        .query_row(
            &format!("SELECT {THREAD_COLS} FROM threads t WHERE t.gm_thrid = ?1"),
            [gm_thrid],
            ThreadRow::from_row,
        )
        .optional()?)
}

/// Threads in a container, newest first.
pub fn list_container(
    conn: &Connection,
    container: Container,
    limit: i64,
    offset: i64,
) -> DbResult<Vec<ThreadRow>> {
    list_container_filtered(conn, container, &ListFilter::none(), limit, offset)
}

/// [`list_container`] narrowed by quick filters (applied before the limit).
pub fn list_container_filtered(
    conn: &Connection,
    container: Container,
    f: &ListFilter,
    limit: i64,
    offset: i64,
) -> DbResult<Vec<ThreadRow>> {
    list_container_at(conn, container, f, limit, offset, None)
}

/// [`list_container_filtered`] that starts after a keyset cursor (fix WP-1; `offset` counts
/// from there). Order: `last_message_at DESC, gm_thrid DESC`.
pub fn list_container_at(
    conn: &Connection,
    container: Container,
    f: &ListFilter,
    limit: i64,
    offset: i64,
    after: Option<super::keyset::Cursor>,
) -> DbResult<Vec<ThreadRow>> {
    let (extra, vals) = f.sql("t", 4);
    let (ks, kvals) = super::keyset::clause(after, 4 + vals.len());
    // The partial index already holds only live unread threads in date order; without
    // statistics the planner would prefer `idx_threads_live` plus a sort.
    let from = if extra.contains("t.unread_count > 0") {
        "threads t INDEXED BY idx_threads_unread_date"
    } else {
        "threads t"
    };
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {THREAD_COLS} FROM {from} WHERE t.container = ?1 AND t.trashed_at IS NULL{extra}{ks}
         ORDER BY t.last_message_at DESC, t.gm_thrid DESC LIMIT ?2 OFFSET ?3"
    ))?;
    let mut p: Vec<Value> = vec![
        container.as_str().to_string().into(),
        limit.into(),
        offset.into(),
    ];
    p.extend(vals);
    p.extend(kvals);
    let rows = stmt.query_map(params_from_iter(p), ThreadRow::from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Threads in a container matching the quick filters (list header "12 of 240").
pub fn count_container_filtered(
    conn: &Connection,
    container: Container,
    f: &ListFilter,
) -> DbResult<i64> {
    let (extra, vals) = f.sql("t", 2);
    let mut p: Vec<Value> = vec![container.as_str().to_string().into()];
    p.extend(vals);
    Ok(conn.query_row(
        &format!(
            "SELECT COUNT(*) FROM threads t WHERE t.container = ?1 AND t.trashed_at IS NULL{extra}"
        ),
        params_from_iter(p),
        |r| r.get(0),
    )?)
}

/// Screener entry: thread + sender of its latest message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScreenerRow {
    pub thread: ThreadRow,
    pub from_addr: String,
    pub from_name: String,
    /// Messages received from this address (filled by the route; 0 until then).
    pub sender_count: i64,
    /// Messages in the thread.
    pub messages: i64,
}

/// Threads in the screener with their latest sender, newest first.
pub fn list_screener(conn: &Connection, limit: i64) -> DbResult<Vec<ScreenerRow>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {THREAD_COLS},
            (SELECT m.from_addr FROM messages m WHERE m.gm_thrid = t.gm_thrid
             ORDER BY m.received_at DESC, m.id DESC LIMIT 1) AS from_addr,
            (SELECT m.from_name FROM messages m WHERE m.gm_thrid = t.gm_thrid
             ORDER BY m.received_at DESC, m.id DESC LIMIT 1) AS from_name,
            (SELECT COUNT(*) FROM messages m WHERE m.gm_thrid = t.gm_thrid) AS n_msgs
         FROM threads t WHERE t.container = 'screener' AND t.trashed_at IS NULL
         ORDER BY t.last_message_at DESC LIMIT ?1"
    ))?;
    let rows = stmt.query_map([limit], |r| {
        Ok(ScreenerRow {
            sender_count: 0,
            messages: r.get("n_msgs")?,
            thread: ThreadRow::from_row(r)?,
            from_addr: r.get::<_, Option<String>>("from_addr")?.unwrap_or_default(),
            from_name: r.get::<_, Option<String>>("from_name")?.unwrap_or_default(),
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn set_suggest_feed(conn: &Connection, gm_thrid: i64, on: bool) -> DbResult<bool> {
    Ok(conn.execute(
        "UPDATE threads SET suggest_feed = ?2 WHERE gm_thrid = ?1",
        params![gm_thrid, on],
    )? > 0)
}

/// Thread counts per container (sidebar). Includes zero counts.
pub fn container_counts(conn: &Connection) -> DbResult<Vec<(Container, i64)>> {
    Ok(container_counts_unread(conn)?
        .into_iter()
        .map(|(c, total, _)| (c, total))
        .collect())
}

/// Per container: (container, threads, threads with unread mail), one pass over
/// `idx_threads_live`. Includes zero counts, in `Container::ALL` order.
pub fn container_counts_unread(conn: &Connection) -> DbResult<Vec<(Container, i64, i64)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT container, COUNT(*), COALESCE(SUM(unread_count > 0), 0)
         FROM threads WHERE trashed_at IS NULL GROUP BY container",
    )?;
    let found: std::collections::HashMap<String, (i64, i64)> = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, (r.get(1)?, r.get(2)?))))?
        .collect::<Result<_, _>>()?;
    Ok(Container::ALL
        .into_iter()
        .map(|c| {
            let (n, u) = found.get(c.as_str()).copied().unwrap_or((0, 0));
            (c, n, u)
        })
        .collect())
}

/// Threads flagged "needs action" outside Done (sidebar "Needs you"); walks the partial
/// index `idx_threads_needs_action` instead of scanning `threads`.
pub const NEEDS_ACTION_COUNT_SQL: &str =
    "SELECT COUNT(*) FROM threads INDEXED BY idx_threads_needs_action
     WHERE needs_action = 1 AND container != 'done' AND trashed_at IS NULL";

pub fn needs_action_count(conn: &Connection) -> DbResult<i64> {
    Ok(conn.query_row(NEEDS_ACTION_COUNT_SQL, [], |r| r.get(0))?)
}

/// Messages of a thread, oldest first.
pub fn thread_messages(conn: &Connection, gm_thrid: i64) -> DbResult<Vec<MessageRow>> {
    let mut stmt = conn.prepare_cached(
        "SELECT * FROM messages WHERE gm_thrid = ?1 ORDER BY received_at ASC, id ASC",
    )?;
    let rows = stmt.query_map([gm_thrid], MessageRow::from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// IMAP UIDs of all messages in a thread (for `UID STORE X-GM-LABELS`).
pub fn thread_uids(conn: &Connection, gm_thrid: i64) -> DbResult<Vec<u32>> {
    let mut stmt =
        conn.prepare_cached("SELECT imap_uid FROM messages WHERE gm_thrid = ?1 ORDER BY imap_uid")?;
    let rows = stmt.query_map([gm_thrid], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Move a thread to `container`. Returns the previous container, or `None`
/// when the thread does not exist.
pub fn set_container(
    conn: &Connection,
    gm_thrid: i64,
    container: Container,
) -> DbResult<Option<Container>> {
    let prev: Option<String> = conn
        .query_row(
            "SELECT container FROM threads WHERE gm_thrid = ?1",
            [gm_thrid],
            |r| r.get(0),
        )
        .optional()?;
    let Some(prev) = prev else { return Ok(None) };
    conn.execute(
        "UPDATE threads SET container = ?2 WHERE gm_thrid = ?1",
        params![gm_thrid, container.as_str()],
    )?;
    Ok(Some(prev.parse().unwrap_or(Container::Screener)))
}

/// Mark every message in a thread read; returns the IMAP UIDs that changed.
pub fn mark_thread_read(conn: &Connection, gm_thrid: i64) -> DbResult<Vec<u32>> {
    let mut stmt = conn.prepare_cached(
        "UPDATE messages SET is_read = 1 WHERE gm_thrid = ?1 AND is_read = 0 RETURNING imap_uid",
    )?;
    let uids: Vec<u32> = stmt
        .query_map([gm_thrid], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    conn.execute(
        "UPDATE threads SET unread_count = 0 WHERE gm_thrid = ?1",
        [gm_thrid],
    )?;
    Ok(uids)
}

pub fn set_kaihuman_ref(conn: &Connection, gm_thrid: i64, reference: &str) -> DbResult<bool> {
    Ok(conn.execute(
        "UPDATE threads SET kaihuman_ref = ?2 WHERE gm_thrid = ?1",
        params![gm_thrid, reference],
    )? > 0)
}

/// Newest message of the thread (reply headers, auto-clear checks).
pub fn latest_message(conn: &Connection, gm_thrid: i64) -> DbResult<Option<MessageRow>> {
    Ok(conn
        .query_row(
            "SELECT * FROM messages WHERE gm_thrid = ?1 ORDER BY received_at DESC, id DESC LIMIT 1",
            [gm_thrid],
            MessageRow::from_row,
        )
        .optional()?)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SearchHit {
    pub thread: ThreadRow,
    /// Best matching message in the thread.
    pub gm_msgid: i64,
    /// Plain-text excerpt around the match (not HTML-escaped).
    pub excerpt: String,
}

/// Turn free user input into a safe FTS5 query: each token quoted, last one
/// prefix-matched, all ANDed. Returns `None` for empty input.
pub fn fts_query(input: &str) -> Option<String> {
    let tokens: Vec<String> = input
        .split_whitespace()
        .map(|t| t.replace('"', ""))
        .filter(|t| !t.is_empty())
        .map(|t| format!("\"{t}\""))
        .collect();
    let (last, rest) = tokens.split_last()?;
    let mut q = rest.join(" ");
    if !q.is_empty() {
        q.push(' ');
    }
    q.push_str(last);
    q.push('*');
    Some(q)
}

/// FTS5 search across messages, one hit per thread, best rank first.
pub fn search(conn: &Connection, input: &str, limit: i64) -> DbResult<Vec<SearchHit>> {
    search_filtered(conn, input, &ListFilter::none(), limit)
}

/// [`search`] narrowed by quick filters (applied before the limit).
pub fn search_filtered(
    conn: &Connection,
    input: &str,
    f: &ListFilter,
    limit: i64,
) -> DbResult<Vec<SearchHit>> {
    let Some(q) = fts_query(input) else {
        return Ok(Vec::new());
    };
    let (extra, vals) = f.sql("t", 3);
    let mut stmt = conn.prepare_cached(&format!(
        "WITH hits AS (
            SELECT m.gm_thrid, m.gm_msgid,
                   snippet(messages_fts, 3, '', '', '…', 16) AS excerpt,
                   bm25(messages_fts) AS rank
            FROM messages_fts JOIN messages m ON m.id = messages_fts.rowid
            WHERE messages_fts MATCH ?1
        ), best AS (
            SELECT gm_thrid, gm_msgid, excerpt, rank,
                   ROW_NUMBER() OVER (PARTITION BY gm_thrid ORDER BY rank) AS rn
            FROM hits
        )
        SELECT {THREAD_COLS}, b.gm_msgid AS hit_msgid, b.excerpt AS excerpt
        FROM best b JOIN threads t ON t.gm_thrid = b.gm_thrid
        WHERE b.rn = 1 AND t.trashed_at IS NULL{extra}
        ORDER BY b.rank, t.last_message_at DESC
        LIMIT ?2"
    ))?;
    let mut p: Vec<Value> = vec![q.into(), limit.into()];
    p.extend(vals);
    let rows = stmt.query_map(params_from_iter(p), |r| {
        Ok(SearchHit {
            thread: ThreadRow::from_row(r)?,
            gm_msgid: r.get("hit_msgid")?,
            excerpt: r.get("excerpt")?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyncState {
    pub uid_validity: u32,
    pub last_uid: u32,
    pub highest_modseq: u64,
}

pub fn get_sync_state(conn: &Connection, mailbox: &str) -> DbResult<Option<SyncState>> {
    Ok(conn
        .query_row(
            "SELECT uid_validity, last_uid, highest_modseq FROM sync_state WHERE mailbox = ?1",
            [mailbox],
            |r| {
                Ok(SyncState {
                    uid_validity: r.get(0)?,
                    last_uid: r.get(1)?,
                    highest_modseq: r.get::<_, i64>(2)? as u64,
                })
            },
        )
        .optional()?)
}

pub fn set_sync_state(conn: &Connection, mailbox: &str, s: SyncState) -> DbResult<()> {
    conn.execute(
        "INSERT INTO sync_state (mailbox, uid_validity, last_uid, highest_modseq, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(mailbox) DO UPDATE SET uid_validity = excluded.uid_validity,
            last_uid = excluded.last_uid, highest_modseq = excluded.highest_modseq,
            updated_at = excluded.updated_at",
        params![
            mailbox,
            s.uid_validity,
            s.last_uid,
            s.highest_modseq as i64,
            now_unix()
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;

    pub(crate) fn msg(
        msgid: i64,
        thrid: i64,
        at: i64,
        from: &str,
        subject: &str,
        body: &str,
    ) -> NewMessage {
        NewMessage {
            gm_msgid: msgid,
            gm_thrid: thrid,
            imap_uid: msgid as u32,
            message_id_header: format!("<{msgid}@test>"),
            from_addr: from.into(),
            from_name: "Sender".into(),
            to_addrs: vec!["me@example.com".into()],
            subject: subject.into(),
            body_text: body.into(),
            received_at: at,
            ..Default::default()
        }
    }

    fn plan(c: &Connection, sql: &str, args: &[Value]) -> String {
        let mut stmt = c.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
        let rows = stmt
            .query_map(params_from_iter(args.iter()), |r| r.get::<_, String>(3))
            .unwrap();
        rows.map(|r| r.unwrap()).collect::<Vec<_>>().join(" | ")
    }

    #[test]
    fn needs_action_count_uses_partial_index() {
        let db = seeded();
        db.with_conn(|c| {
            let p = plan(c, NEEDS_ACTION_COUNT_SQL, &[]);
            assert!(p.contains("idx_threads_needs_action"), "{p}");
            c.execute("UPDATE threads SET needs_action = 1 WHERE rowid % 2 = 0", [])?;
            let old: i64 = c.query_row(
                "SELECT COUNT(*) FROM threads WHERE needs_action = 1 AND container != 'done' AND trashed_at IS NULL",
                [],
                |r| r.get(0),
            )?;
            assert_eq!(needs_action_count(c)?, old);
            Ok(())
        })
        .unwrap();
    }

    fn old_container_counts(conn: &Connection) -> DbResult<Vec<(Container, i64)>> {
        let mut out = Vec::new();
        for c in Container::ALL {
            let n: i64 = conn.query_row(
                "SELECT COUNT(*) FROM threads WHERE container = ?1 AND trashed_at IS NULL",
                [c.as_str()],
                |r| r.get(0),
            )?;
            out.push((c, n));
        }
        Ok(out)
    }

    fn seeded() -> Db {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let cs = [
                Container::Feed,
                Container::Feed,
                Container::Done,
                Container::Screener,
            ];
            for i in 0..12i64 {
                let mut m = msg(i + 1, 100 + i, 1000 + i, "a@x.com", "S", "b");
                m.is_read = i % 3 == 0;
                upsert_message(c, &m, cs[(i % 4) as usize])?;
            }
            crate::db::trash::trash(c, 101)?;
            crate::db::trash::trash(c, 103)?;
            Ok(())
        })
        .unwrap();
        db
    }

    #[test]
    fn container_counts_match_old_and_use_index() {
        let db = seeded();
        db.with_conn(|c| {
            let new = container_counts(c)?;
            assert_eq!(new, old_container_counts(c)?);
            assert_eq!(new.len(), Container::ALL.len());
            assert!(new.iter().map(|x| x.1).sum::<i64>() == 10);
            for (cont, total, unread) in container_counts_unread(c)? {
                let u: i64 = c.query_row(
                    "SELECT COUNT(*) FROM threads
                     WHERE container = ?1 AND unread_count > 0 AND trashed_at IS NULL",
                    [cont.as_str()],
                    |r| r.get(0),
                )?;
                assert_eq!(unread, u);
                assert_eq!(total, new.iter().find(|x| x.0 == cont).unwrap().1);
            }
            let p = plan(
                c,
                "SELECT container, COUNT(*), COALESCE(SUM(unread_count > 0), 0)
                 FROM threads WHERE trashed_at IS NULL GROUP BY container",
                &[],
            );
            assert!(p.contains("idx_threads_live"), "{p}");
            assert!(
                !p.contains("SCAN threads") || p.contains("INDEX idx_threads_live"),
                "{p}"
            );
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn container_list_uses_date_indexes() {
        let db = seeded();
        db.with_conn(|c| {
            let sql = "SELECT t.gm_thrid FROM threads t WHERE t.container = ?1
                       AND t.trashed_at IS NULL ORDER BY t.last_message_at DESC LIMIT 50";
            let a = [Value::from("feed".to_string())];
            let p = plan(c, sql, &a);
            assert!(
                p.contains("idx_threads_container_date") || p.contains("idx_threads_unread_date"),
                "{p}"
            );
            assert!(
                !p.contains("SCAN threads") && !p.contains("TEMP B-TREE"),
                "{p}"
            );
            let f = ListFilter {
                filters: crate::db::filters::Filters::parse("unread"),
                ..ListFilter::none()
            };
            let (extra, vals) = f.sql("t", 4);
            assert!(extra.contains("t.unread_count > 0"), "{extra}");
            let sql = format!(
                "SELECT t.gm_thrid FROM threads t INDEXED BY idx_threads_unread_date
                 WHERE t.container = ?1 AND t.trashed_at IS NULL{extra}
                 ORDER BY t.last_message_at DESC LIMIT ?2 OFFSET ?3"
            );
            let mut a = vec![Value::from("feed".to_string()), 50.into(), 0.into()];
            a.extend(vals);
            let p = plan(c, &sql, &a);
            assert!(p.contains("idx_threads_unread_date"), "{p}");
            assert!(
                !p.contains("SCAN threads") && !p.contains("TEMP B-TREE"),
                "{p}"
            );
            let rows = list_container_filtered(c, Container::Feed, &f, 50, 0)?;
            assert!(rows.iter().all(|t| t.unread_count > 0) && !rows.is_empty());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn container_roundtrip() {
        for c in Container::ALL {
            assert_eq!(c.as_str().parse::<Container>().unwrap(), c);
        }
        assert_eq!(
            Container::NeedsAnswer.gmail_label().as_deref(),
            Some("c/needs-answer")
        );
        assert_eq!(Container::Done.gmail_label(), None);
        assert_eq!(Container::from_gmail_label("c/feed"), Some(Container::Feed));
        assert_eq!(Container::from_gmail_label("c/done"), None);
        assert_eq!(Container::from_gmail_label("\\Inbox"), None);
    }

    #[test]
    fn upsert_thread_and_messages() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            assert!(upsert_message(
                c,
                &msg(1, 100, 1000, "a@x.com", "Hello", "first body"),
                Container::Screener
            )?);
            assert!(upsert_message(
                c,
                &msg(2, 100, 2000, "b@x.com", "Re: Hello", "second   body\nhere"),
                Container::Feed
            )?);

            let t = get_thread(c, 100)?.unwrap();
            assert_eq!(t.subject, "Hello");
            assert_eq!(t.container, "screener", "existing thread keeps container");
            assert_eq!(t.last_message_at, 2000);
            assert_eq!(t.unread_count, 2);
            assert_eq!(t.snippet, "second body here");

            // Re-upsert same msgid: update, not duplicate.
            let mut m = msg(1, 100, 1000, "a@x.com", "Hello", "first body");
            m.is_read = true;
            m.labels = vec!["\\Inbox".into(), "c/screener".into()];
            assert!(!upsert_message(c, &m, Container::Screener)?);
            let msgs = thread_messages(c, 100)?;
            assert_eq!(msgs.len(), 2);
            assert_eq!(msgs[0].gm_msgid, 1);
            assert_eq!(msgs[0].labels, vec!["\\Inbox", "c/screener"]);
            assert_eq!(get_thread(c, 100)?.unwrap().unread_count, 1);

            assert_eq!(thread_uids(c, 100)?, vec![1, 2]);
            assert_eq!(mark_thread_read(c, 100)?, vec![2]);
            assert_eq!(get_thread(c, 100)?.unwrap().unread_count, 0);

            assert!(update_message_flags(c, 2, &[], false)?);
            assert_eq!(get_thread(c, 100)?.unwrap().unread_count, 1);
            assert!(!update_message_flags(c, 999, &[], false)?);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn container_queries_and_moves() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            upsert_message(c, &msg(1, 10, 100, "a@x.com", "old", "x"), Container::Feed)?;
            upsert_message(c, &msg(2, 20, 300, "a@x.com", "new", "x"), Container::Feed)?;
            upsert_message(
                c,
                &msg(3, 30, 200, "a@x.com", "other", "x"),
                Container::Screener,
            )?;

            let feed = list_container(c, Container::Feed, 50, 0)?;
            assert_eq!(
                feed.iter().map(|t| t.gm_thrid).collect::<Vec<_>>(),
                vec![20, 10]
            );
            assert_eq!(list_container(c, Container::Feed, 1, 1)?[0].gm_thrid, 10);

            assert_eq!(
                set_container(c, 10, Container::Done)?,
                Some(Container::Feed)
            );
            assert_eq!(set_container(c, 999, Container::Done)?, None);
            let counts = container_counts(c)?;
            assert!(counts.contains(&(Container::Feed, 1)));
            assert!(counts.contains(&(Container::Done, 1)));
            assert!(counts.contains(&(Container::Waiting, 0)));

            assert!(set_kaihuman_ref(c, 20, "kh-1")?);
            assert_eq!(
                get_thread(c, 20)?.unwrap().kaihuman_ref.as_deref(),
                Some("kh-1")
            );
            assert_eq!(latest_message(c, 20)?.unwrap().gm_msgid, 2);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn fts_search() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            upsert_message(
                c,
                &msg(
                    1,
                    10,
                    100,
                    "billing@vendor.com",
                    "Invoice #2026-041",
                    "Please pay the invoice by Friday",
                ),
                Container::PaperTrail,
            )?;
            upsert_message(
                c,
                &msg(
                    2,
                    10,
                    200,
                    "billing@vendor.com",
                    "Re: Invoice",
                    "Reminder: invoices are overdue",
                ),
                Container::PaperTrail,
            )?;
            upsert_message(
                c,
                &msg(
                    3,
                    20,
                    300,
                    "friend@home.org",
                    "Dinner",
                    "Running late for dinner",
                ),
                Container::NeedsAnswer,
            )?;

            // Porter stemming + one hit per thread.
            let hits = search(c, "invoice", 10)?;
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].thread.gm_thrid, 10);

            // Prefix match on last token, sender field.
            let hits = search(c, "frie", 10)?;
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].thread.gm_thrid, 20);
            assert!(hits[0].excerpt.contains("late"));

            // AND semantics.
            assert!(search(c, "dinner invoice", 10)?.is_empty());
            // Hostile input does not error.
            assert!(search(c, "\"(AND NEAR* OR -", 10).is_ok());
            assert!(search(c, "   ", 10)?.is_empty());

            // Updated body reindexed via messages_au trigger.
            upsert_message(
                c,
                &msg(3, 20, 300, "friend@home.org", "Dinner", "Lunch instead"),
                Container::NeedsAnswer,
            )?;
            assert!(search(c, "dinner late", 10)?.is_empty());
            assert_eq!(search(c, "lunch", 10)?.len(), 1);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn sync_state_roundtrip() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            assert!(get_sync_state(c, "[Gmail]/All Mail")?.is_none());
            let s = SyncState {
                uid_validity: 7,
                last_uid: 42,
                highest_modseq: u64::MAX >> 1,
            };
            set_sync_state(c, "[Gmail]/All Mail", s)?;
            assert_eq!(get_sync_state(c, "[Gmail]/All Mail")?, Some(s));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn snippet_truncates_on_char_boundary() {
        assert_eq!(make_snippet("ééé  ééé", 4), "ééé …");
        assert_eq!(make_snippet("short", 10), "short");
    }
}
