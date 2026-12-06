//! Thread → Markdown.

use crate::db::threads::MessageRow;
use crate::web::templates::fmt_time;

fn iso(ts: i64) -> String {
    format!("{}Z", fmt_time(ts).replacen(' ', "T", 1))
}

/// Crude tag stripper, used only when a message stored no plain-text body.
fn html_to_text(h: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    let mut tag = String::new();
    for c in h.chars() {
        match c {
            '<' => {
                in_tag = true;
                tag.clear();
            }
            '>' if in_tag => {
                in_tag = false;
                let t = tag.trim_start_matches('/').to_ascii_lowercase();
                if t.starts_with("br")
                    || t.starts_with('p')
                    || t.starts_with("div")
                    || t.starts_with("li")
                {
                    out.push('\n');
                }
            }
            _ if in_tag => tag.push(c),
            _ => out.push(c),
        }
    }
    out.replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Backslash-escape Markdown and HTML punctuation so text stays literal.
fn escape_md(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(
            c,
            '\\' | '`' | '*' | '_' | '[' | ']' | '(' | ')' | '<' | '>' | '#' | '|' | '!' | '~'
        ) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Fence longer than any backtick run in `body`, so the body cannot close it.
fn fenced(body: &str) -> String {
    let (mut run, mut max) = (0, 0);
    for c in body.chars() {
        run = if c == '`' { run + 1 } else { 0 };
        max = max.max(run);
    }
    let fence = "`".repeat((max + 1).max(3));
    format!("{fence}\n{body}\n{fence}")
}

fn from_line(m: &MessageRow) -> String {
    if m.from_name.is_empty() {
        m.from_addr.clone()
    } else {
        format!("{} <{}>", escape_md(&m.from_name), m.from_addr)
    }
}

/// `# subject` then one block per message (oldest first).
pub fn thread_markdown(subject: &str, msgs: &[MessageRow]) -> String {
    let subject = one_line(subject);
    let mut s = format!(
        "# {}\n",
        if subject.is_empty() {
            "(no subject)".to_string()
        } else {
            escape_md(&subject)
        }
    );
    for m in msgs {
        s.push_str(&format!("\n## {}\n\n", one_line(&from_line(m))));
        s.push_str(&format!("- **From:** {}\n", one_line(&from_line(m))));
        if !m.to_addrs.is_empty() {
            s.push_str(&format!("- **To:** {}\n", one_line(&m.to_addrs.join(", "))));
        }
        if !m.cc_addrs.is_empty() {
            s.push_str(&format!("- **Cc:** {}\n", one_line(&m.cc_addrs.join(", "))));
        }
        s.push_str(&format!("- **Date:** {}\n", iso(m.received_at)));
        if m.has_attachments {
            s.push_str("- **Attachments:** yes (file names are not stored)\n");
        }
        let body = if m.body_text.trim().is_empty() {
            m.body_html_clean
                .as_deref()
                .map(html_to_text)
                .unwrap_or_default()
        } else {
            m.body_text.clone()
        };
        s.push('\n');
        s.push_str(&fenced(body.trim().replace("\r\n", "\n").as_str()));
        s.push('\n');
    }
    s
}

/// Filesystem-safe slug of a subject (ASCII, max 50 chars) plus the thread id.
pub fn file_name(subject: &str, gm_thrid: i64) -> String {
    let mut slug = String::new();
    for c in subject.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    let slug: String = slug.trim_end_matches('-').chars().take(50).collect();
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() {
        format!("thread-{gm_thrid}.md")
    } else {
        format!("{slug}-{gm_thrid}.md")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(text: &str, html: Option<&str>) -> MessageRow {
        MessageRow {
            id: 1,
            gm_msgid: 1,
            gm_thrid: 7,
            imap_uid: 1,
            message_id_header: "<1@x>".into(),
            in_reply_to: None,
            references_header: None,
            from_addr: "ann@x.com".into(),
            from_name: "Ann".into(),
            to_addrs: vec!["me@e.com".into()],
            cc_addrs: vec!["c@e.com".into()],
            subject: "s".into(),
            body_text: text.into(),
            body_html_clean: html.map(Into::into),
            labels: vec![],
            is_read: true,
            has_attachments: true,
            has_ics: false,
            received_at: 86_400 + 3661,
        }
    }

    #[test]
    fn renders_headers_body_and_html_fallback() {
        let md = thread_markdown(
            "Hi\nthere",
            &[
                msg("Body\r\nline", None),
                msg("", Some("<p>A &amp; B</p><br>C")),
            ],
        );
        assert!(md.starts_with("# Hi there\n"));
        assert!(md.contains("- **From:** Ann <ann@x.com>\n"));
        assert!(md.contains("- **To:** me@e.com\n- **Cc:** c@e.com\n"));
        assert!(md.contains("- **Date:** 1970-01-02T01:01Z\n"));
        assert!(md.contains("Attachments"));
        assert!(md.contains("Body\nline\n"));
        assert!(md.contains("A & B\n\nC") || md.contains("A & B\nC"), "{md}");
    }

    #[test]
    fn slugs_are_safe() {
        assert_eq!(file_name("Re: Q3 plan / ../etc", 9), "re-q3-plan-etc-9.md");
        assert_eq!(file_name("日本語", 9), "thread-9.md");
        assert_eq!(file_name("", 3), "thread-3.md");
    }
}
