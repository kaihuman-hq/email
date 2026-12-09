//! RFC 5322 bytes of a server draft for the Gmail Drafts mirror (`db/gmail_drafts.rs`).
//! Text plus the uploads the draft holds (left out over the provider's size cap). Every copy
//! starts with an `X-Kaihuman-Draft: <key>` header so the importer knows the copy is ours.

use rusqlite::Connection;
use serde_json::Value;

use crate::config::Config;
use crate::db::{DbResult, drafts, threads};
use crate::sender::{OutgoingEmail, build_mime, generate_message_id, reply_headers};

/// Header that marks a Gmail draft as written by this server (value = the draft key).
pub const MARKER: &str = "X-Kaihuman-Draft";

/// Largest total of files mirrored: the provider's sending cap, but never above what an IMAP
/// APPEND to Gmail takes (25 MB).
pub fn mirror_limit(provider_cap: u64) -> u64 {
    provider_cap.min(25 * 1024 * 1024)
}

/// Size cap for the files of the draft written from `from`: its identity's provider cap (the
/// default identity when unknown), at most 25 MB.
pub fn limit_for(cfg: &Config, from: &str) -> u64 {
    let ident = cfg.identity(bare(from)).or_else(|| cfg.default_identity());
    let cap = ident
        .and_then(|i| cfg.providers.get(&i.provider))
        .map_or(25 * 1024 * 1024, |p| p.max_attachment_bytes());
    mirror_limit(cap)
}

/// True when the header block of `raw` carries [`MARKER`] (the body is not searched).
pub fn is_marked(raw: &[u8]) -> bool {
    let end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .or_else(|| raw.windows(2).position(|w| w == b"\n\n"))
        .unwrap_or(raw.len());
    let head = String::from_utf8_lossy(&raw[..end]).to_ascii_lowercase();
    let needle = format!("{}:", MARKER.to_ascii_lowercase());
    head.lines().any(|l| l.starts_with(&needle))
}

/// `Name <a@b>` / `a@b` -> `a@b`.
fn bare(a: &str) -> &str {
    match (a.find('<'), a.rfind('>')) {
        (Some(l), Some(r)) if l < r => a[l + 1..r].trim(),
        _ => a.trim(),
    }
}

/// Comma / semicolon / newline separated addresses; only plausible ones (`x@y`, no controls).
fn addrs(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_str)
        .unwrap_or_default()
        .split([',', ';', '\n'])
        .map(bare)
        .filter(|a| a.contains('@') && !a.chars().any(|c| c.is_whitespace() || c.is_control()))
        .map(str::to_string)
        .collect()
}

/// Build the draft `key` (`fields` = the row's JSON object text) with a fresh Message-ID.
/// Returns `(message_id, raw)`. A numeric key is a reply: In-Reply-To / References come from
/// the thread's latest message so Gmail files the draft in that thread.
pub fn build(
    conn: &Connection,
    cfg: &Config,
    key: &str,
    body: &str,
    fields: &str,
) -> DbResult<(String, Vec<u8>)> {
    let f: Value = serde_json::from_str(fields).unwrap_or(Value::Null);
    let text = |k: &str| f.get(k).and_then(Value::as_str).unwrap_or_default();
    let ident = cfg
        .identity(bare(text("from")))
        .or_else(|| cfg.default_identity());
    let (from, from_name) = match ident {
        Some(i) => (i.email.clone(), i.name.clone()),
        None => (cfg.gmail.username.clone(), String::new()),
    };
    let (mut in_reply_to, mut references) = (None, Vec::new());
    if let Ok(thrid) = key.parse::<i64>()
        && let Some(m) = threads::latest_message(conn, thrid)?
    {
        (in_reply_to, references) =
            reply_headers(&m.message_id_header, m.references_header.as_deref());
    }
    let message_id = generate_message_id(&from);
    let limit = ident
        .and_then(|i| cfg.providers.get(&i.provider))
        .map_or(25 * 1024 * 1024, |p| p.max_attachment_bytes());
    let limit = mirror_limit(limit);
    let attachments = held_files(conn, key, &f, limit)?;
    let email = OutgoingEmail {
        to: addrs(f.get("to")),
        cc: addrs(f.get("cc")),
        bcc: addrs(f.get("bcc")),
        subject: text("subject").replace(['\r', '\n'], " "),
        text: body.to_string(),
        message_id: message_id.clone(),
        in_reply_to,
        references,
        from,
        from_name,
        attachments,
        ..Default::default()
    };
    let mut raw = format!("{MARKER}: {key}\r\n").into_bytes();
    raw.extend(build_mime(&email));
    Ok((message_id, raw))
}

/// The uploads the draft lists (`fields.atts`) and still holds, in that order. Over `limit`
/// bytes in total none are mirrored: the text still is.
fn held_files(
    conn: &Connection,
    key: &str,
    fields: &Value,
    limit: u64,
) -> DbResult<Vec<crate::sender::Attachment>> {
    let metas = drafts::files(conn, key, &drafts::att_ids(fields))?;
    let total: u64 = metas.iter().map(|m| m.size).sum();
    if total > limit {
        tracing::warn!(%key, total, limit, "draft files too large for the Gmail copy; left out");
        return Ok(Vec::new());
    }
    drafts::load_files(conn, key, &metas)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Config {
        Config::from_toml_str(
            r#"
[server]
auth_token_env = "PATH"
[gmail]
username = "me@gmail.com"
app_password_env = "PATH"
"#,
        )
        .unwrap()
    }

    #[test]
    fn builds_a_plain_draft() {
        let mut c = Connection::open_in_memory().unwrap();
        crate::db::migrate(&mut c).unwrap();
        let (id, raw) = build(
            &c,
            &cfg(),
            "new",
            "hello",
            r#"{"to":"A <a@x.example>, b@y.example","subject":"Hi\nthere"}"#,
        )
        .unwrap();
        let s = String::from_utf8(raw).unwrap();
        assert!(s.contains(id.trim_matches(['<', '>'])), "{s}");
        assert!(
            s.contains("a@x.example") && s.contains("b@y.example"),
            "{s}"
        );
        assert!(
            s.contains("Subject: Hi there") && s.contains("hello"),
            "{s}"
        );
        assert!(!s.contains("In-Reply-To"));
    }

    #[test]
    fn mirror_cap_never_exceeds_the_gmail_append_limit() {
        const MB: u64 = 1024 * 1024;
        assert_eq!(mirror_limit(28 * MB), 25 * MB);
        assert_eq!(mirror_limit(10 * MB), 10 * MB);
    }

    #[test]
    fn marker_is_the_first_header_and_only_headers_count() {
        let mut c = Connection::open_in_memory().unwrap();
        crate::db::migrate(&mut c).unwrap();
        let (_, raw) = build(&c, &cfg(), "42", "hello", "{}").unwrap();
        assert!(raw.starts_with(b"X-Kaihuman-Draft: 42\r\n"));
        assert!(is_marked(&raw));
        assert!(!is_marked(b"Subject: x\r\n\r\nX-Kaihuman-Draft: 1\r\n"));
        assert!(is_marked(b"Subject: x\nx-kaihuman-draft: 1\n\nbody"));
    }

    #[test]
    fn held_files_are_attached_in_order_and_left_out_over_the_cap() {
        use crate::db::{drafts, outbox_attachments as oa};
        let mut c = Connection::open_in_memory().unwrap();
        crate::db::migrate(&mut c).unwrap();
        let a = oa::insert_pending(&c, "a.txt", "text/plain", b"AAAA", 1).unwrap();
        let b = oa::insert_pending(&c, "b.txt", "text/plain", b"BBBB", 1).unwrap();
        let ids = [b.id.clone(), a.id.clone()];
        let d = drafts::Draft {
            key: "new".into(),
            body: "x".into(),
            fields: "{}".into(),
            updated_at: 1,
            rev: 0,
        };
        drafts::put(&mut c, &d, None, &ids, 1).unwrap();
        let fields = serde_json::json!({ "atts": ids.join(",") });
        let files = held_files(&c, "new", &fields, 100).unwrap();
        let names: Vec<_> = files.iter().map(|f| f.filename.as_str()).collect();
        assert_eq!(names, ["b.txt", "a.txt"]);
        assert!(held_files(&c, "new", &fields, 7).unwrap().is_empty());
        // Files of another draft are not picked up.
        assert!(held_files(&c, "other", &fields, 100).unwrap().is_empty());
    }
}
