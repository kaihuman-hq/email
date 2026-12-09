//! RFC 5322 bytes of a server draft for the Gmail Drafts mirror (`db/gmail_drafts.rs`).
//! Plain text only: attachments held by a draft are not mirrored (gap).

use rusqlite::Connection;
use serde_json::Value;

use crate::config::Config;
use crate::db::{DbResult, threads};
use crate::sender::{OutgoingEmail, build_mime, generate_message_id, reply_headers};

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
        ..Default::default()
    };
    Ok((message_id, build_mime(&email)))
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
}
