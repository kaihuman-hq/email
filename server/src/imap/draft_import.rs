//! Drafts written in Gmail become server drafts (fix WP-2 follow-up). A `\Draft` message that
//! is not our own mirror copy lands in `drafts` under the key of the thread it replies to, or
//! `new`. It never replaces local edits, and it counts as mirrored (`gmail_drafts`), so it is
//! not exported again until it is edited here. Files of such drafts become held uploads of the
//! draft (`outbox_attachments.draft_key`), within the sending cap of its identity.
//! A draft with no thread takes the `new` slot when that is free, else its own key `new:<id>`.

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::json;

use super::client::FetchedMessage;
use super::{draft_mime, parse};
use crate::config::Config;
use crate::db::drafts::{self, Draft, Put};
use crate::db::{DbResult, gmail_drafts, now_unix, outbox_attachments};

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

/// Store the files of `raw` as pending uploads, in order, within `limit` bytes in total. A file
/// that would pass the cap is skipped (logged). Returns the upload ids.
fn store_files(conn: &Connection, raw: &[u8], limit: u64, now: i64) -> DbResult<Vec<String>> {
    let mut ids = Vec::new();
    let mut total = 0u64;
    for (meta, data) in parse::attachments(raw) {
        let size = data.len() as u64;
        if total + size > limit {
            tracing::warn!(file = %meta.filename, size, limit, "Gmail draft file over the cap; skipped");
            continue;
        }
        total += size;
        let m = outbox_attachments::insert_pending(
            conn,
            &meta.filename,
            &meta.content_type,
            &data,
            now,
        )?;
        ids.push(m.id);
    }
    Ok(ids)
}

/// Import `f` (a Gmail `\Draft` message). Returns the draft key written, `None` when the
/// message is ours, unparseable, or would overwrite local edits.
pub fn import(
    conn: &mut Connection,
    cfg: &Config,
    f: &FetchedMessage,
    now_ms: i64,
) -> DbResult<Option<String>> {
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
    let mut key = resave
        .map(|(k, _)| k)
        .unwrap_or_else(|| thread.map_or("new".to_string(), |t| t.to_string()));
    let mut old = drafts::get(conn, &key)?;
    // The `new` slot keeps another draft (Gmail's or ours) unless it is empty and unedited
    // here: a further draft with no thread gets a key of its own.
    if key == "new"
        && !was_resave
        && old.as_ref().is_some_and(|o| {
            gmail_drafts::synced_rev(conn, &key).ok().flatten() != Some(o.rev)
                || !gmail_drafts::is_empty(&o.body, &o.fields)
        })
    {
        key = format!("new:{}", f.gm_msgid);
        old = drafts::get(conn, &key)?;
    }
    if let Some(old) = &old
        && gmail_drafts::synced_rev(conn, &key)? != Some(old.rev)
    {
        tracing::info!(%key, "Gmail draft not imported: the draft here has newer edits");
        return Ok(None);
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
    // Files: stored first, they replace what the (unedited) draft held.
    let from = p.from_addr.clone();
    let limit = draft_mime::limit_for(cfg, &from);
    let now = now_unix();
    let files = store_files(conn, raw, limit, now)?;
    if !files.is_empty() {
        fields["atts"] = files.join(",").into();
    }
    let previous: Vec<String> = {
        let mut st = conn.prepare(
            "SELECT id FROM outbox_attachments WHERE draft_key = ?1 AND outbox_id IS NULL",
        )?;
        st.query_map([&key], |r| r.get(0))?
            .collect::<Result<_, _>>()?
    };
    let d = Draft {
        key: key.clone(),
        body: p.body_text.trim_end().to_string(),
        fields: fields.to_string(),
        updated_at: now_ms,
        rev: 0,
    };
    // Based on the revision just read: a write that slipped in meanwhile wins.
    let base = old.map(|o| o.rev);
    match drafts::put(conn, &d, base, &files, now)? {
        Put::Saved(rev) => {
            for id in &previous {
                outbox_attachments::delete_pending(conn, id)?;
            }
            gmail_drafts::imported(conn, &key, rev, &p.message_id, f.gm_msgid)?;
            Ok(Some(key))
        }
        Put::Stale(_) => {
            for id in &files {
                outbox_attachments::delete_pending(conn, id)?;
            }
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn files_over_the_cap_are_skipped_and_the_text_is_kept() {
        use crate::imap::client::FetchedMessage;
        let cfg = crate::config::Config::from_toml_str(
            "[server]\nauth_token_env = \"PATH\"\n[gmail]\nusername = \"me@gmail.com\"\n",
        )
        .unwrap();
        let mut c = rusqlite::Connection::open_in_memory().unwrap();
        crate::db::migrate(&mut c).unwrap();
        let file = |name: &str, n: usize| {
            format!(
                "--B\r\nContent-Type: text/plain; name=\"{name}\"\r\nContent-Disposition: attachment; filename=\"{name}\"\r\n\r\n{}\r\n",
                "x".repeat(n)
            )
        };
        let mime = format!(
            "From: me@gmail.com\r\nTo: b@x.example\r\nSubject: S\r\nMessage-ID: <c1@x>\r\n\
MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"B\"\r\n\r\n--B\r\n\
Content-Type: text/plain\r\n\r\nhello\r\n{}{}{}--B--\r\n",
            file("a.bin", 20 << 20),
            file("b.bin", 10 << 20),
            file("c.bin", 1 << 20)
        );
        let f = FetchedMessage {
            gm_msgid: 5,
            gm_thrid: 9,
            raw: Some(mime.into_bytes()),
            ..Default::default()
        };
        assert_eq!(
            super::import(&mut c, &cfg, &f, 1).unwrap().as_deref(),
            Some("new")
        );
        let names: Vec<String> = c
            .prepare(
                "SELECT filename FROM outbox_attachments WHERE draft_key = 'new' ORDER BY filename",
            )
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        // 20 MB fits, 10 MB would pass 25 MB and is skipped, 1 MB still fits.
        assert_eq!(names, ["a.bin", "c.bin"]);
        let d = crate::db::drafts::get(&c, "new").unwrap().unwrap();
        assert_eq!(d.body, "hello");
    }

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
