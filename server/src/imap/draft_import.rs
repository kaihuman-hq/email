//! Drafts written in Gmail become server drafts (fix WP-2 follow-up). A `\Draft` message that
//! is not our own mirror copy lands in `drafts` under the key of the thread it replies to, or
//! `new`. It never replaces local edits, and it counts as mirrored (`gmail_drafts`), so it is
//! not exported again until it is edited here. Attachments of such drafts are not imported.

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::json;

use super::client::FetchedMessage;
use super::{draft_mime, parse};
use crate::db::drafts::{self, Draft, Put};
use crate::db::{DbResult, gmail_drafts, now_unix};

/// Stored message with one of two spellings of a Message-ID (uses `idx_messages_msgid_header`).
const THREAD_BY_MSGID: &str =
    "SELECT gm_thrid FROM messages WHERE message_id_header IN (?1, ?2) LIMIT 1";

/// Thread a draft replies to: its In-Reply-To / References against stored Message-IDs, else
/// Gmail's own thread id when that thread is known.
fn thread_of(conn: &Connection, p: &parse::ParsedMessage, gm_thrid: u64) -> DbResult<Option<i64>> {
    let ids = p.in_reply_to.iter().chain(p.references.iter());
    for id in ids.flat_map(|s| s.split_whitespace()) {
        let bare = id.trim_matches(['<', '>']);
        let thrid: Option<i64> = conn
            .query_row(THREAD_BY_MSGID, params![id, bare], |r| r.get(0))
            .optional()?;
        if thrid.is_some() {
            return Ok(thrid);
        }
    }
    Ok(conn
        .query_row(
            "SELECT gm_thrid FROM threads WHERE gm_thrid = ?1",
            [gm_thrid as i64],
            |r| r.get(0),
        )
        .optional()?)
}

/// Import `f` (a Gmail `\Draft` message). Returns the draft key written, `None` when the
/// message is ours, unparseable, or would overwrite local edits.
pub fn import(conn: &mut Connection, f: &FetchedMessage, now_ms: i64) -> DbResult<Option<String>> {
    let Some(raw) = f.raw.as_deref() else {
        return Ok(None);
    };
    let Some(p) = parse::parse(raw) else {
        return Ok(None);
    };
    if draft_mime::is_marked(raw) || gmail_drafts::is_ours(conn, &p.message_id)? {
        return Ok(None);
    }
    // A re-save in Gmail keeps the Message-ID but has a new X-GM-MSGID.
    let resave = gmail_drafts::imported_copy(conn, &p.message_id)?;
    if resave
        .as_ref()
        .is_some_and(|(_, id)| *id == f.gm_msgid as i64)
    {
        return Ok(None);
    }
    let thread = thread_of(conn, &p, f.gm_thrid)?;
    let was_resave = resave.is_some();
    let key = resave
        .map(|(k, _)| k)
        .unwrap_or_else(|| thread.map_or("new".to_string(), |t| t.to_string()));
    let old = drafts::get(conn, &key)?;
    if let Some(old) = &old {
        if gmail_drafts::synced_rev(conn, &key)? != Some(old.rev) {
            tracing::info!(%key, "Gmail draft not imported: the draft here has newer edits");
            return Ok(None);
        }
        // The single `new` slot keeps another draft (Gmail's or ours) unless it is empty.
        if key == "new" && !was_resave && !gmail_drafts::is_empty(&old.body, &old.fields) {
            tracing::debug!("Gmail draft not imported: the `new` slot holds another draft");
            return Ok(None);
        }
    }
    let bcc = mail_parser::MessageParser::default()
        .parse(raw)
        .and_then(|m| {
            m.bcc()
                .map(|a| a.iter().filter_map(|x| x.address().map(str::to_string)))
                .map(|i| i.collect::<Vec<_>>().join(", "))
        })
        .unwrap_or_default();
    let mut fields = json!({
        "to": p.to_addrs.join(", "),
        "cc": p.cc_addrs.join(", "),
        "bcc": bcc,
        "subject": p.subject,
    });
    if thread.is_some() {
        fields["mode"] = "reply".into();
    }
    let d = Draft {
        key: key.clone(),
        body: p.body_text.trim_end().to_string(),
        fields: fields.to_string(),
        updated_at: now_ms,
        rev: 0,
    };
    // Based on the revision just read: a write that slipped in meanwhile wins.
    let base = old.map(|o| o.rev);
    match drafts::put(conn, &d, base, &[], now_unix())? {
        Put::Saved(rev) => {
            gmail_drafts::imported(conn, &key, rev, &p.message_id, f.gm_msgid)?;
            Ok(Some(key))
        }
        Put::Stale(_) => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reply_lookup_uses_the_message_id_index() {
        let mut c = rusqlite::Connection::open_in_memory().unwrap();
        crate::db::migrate(&mut c).unwrap();
        let mut st = c
            .prepare(&format!("EXPLAIN QUERY PLAN {}", super::THREAD_BY_MSGID))
            .unwrap();
        let plan: Vec<String> = st
            .query_map(["<a@x>", "a@x"], |r| r.get(3))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert!(
            plan.iter().any(|l| l.contains("idx_messages_msgid_header")),
            "{plan:?}"
        );
    }
}
