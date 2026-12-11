//! Project timeline as Markdown: a header (project name, export date) and one line per message,
//! oldest first. Pure; the route is `GET /projects/export.md` (`web/project_routes.rs`).

/// One message of the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub gm_thrid: i64,
    pub at: i64,
    pub from_name: String,
    pub from_addr: String,
    pub subject: String,
}

fn civil(at: i64) -> (i64, i64, i64) {
    crate::web::templates::civil(at.div_euclid(86_400))
}

/// `YYYY-MM-DD` (UTC).
pub fn date(at: i64) -> String {
    let (y, m, d) = civil(at);
    format!("{y:04}-{m:02}-{d:02}")
}

fn stamp(at: i64) -> String {
    let s = at.rem_euclid(86_400);
    format!("{} {:02}:{:02} UTC", date(at), s / 3600, s % 3600 / 60)
}

/// Single line, link text safe: newlines folded, `\ [ ]` escaped.
fn text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.split_whitespace().collect::<Vec<_>>().join(" ").chars() {
        if matches!(c, '\\' | '[' | ']' | '<' | '>' | '`' | '*' | '_') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The whole file. `rows` must be oldest first; `base_url` is the app's public URL.
pub fn render(name: &str, now: i64, base_url: &str, rows: &[Entry]) -> String {
    let base = base_url.trim_end_matches('/');
    let mut out = format!(
        "# {}\n\nTimeline export · {} · {} message{}\n\n",
        text(name),
        date(now),
        rows.len(),
        if rows.len() == 1 { "" } else { "s" },
    );
    for e in rows {
        let who = if e.from_name.trim().is_empty() {
            text(&e.from_addr)
        } else {
            format!(
                "{} {}",
                text(&e.from_name),
                text(&format!("<{}>", e.from_addr))
            )
        };
        let subject = if e.subject.trim().is_empty() {
            "(no subject)".to_string()
        } else {
            text(&e.subject)
        };
        out.push_str(&format!(
            "- {} · {who} · {subject} · [thread]({base}/threads/{})\n",
            stamp(e.at),
            e.gm_thrid
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_and_folds() {
        let e = Entry {
            gm_thrid: 7,
            at: 0,
            from_name: "A [x]".into(),
            from_addr: "a@x.com".into(),
            subject: "Re: [ci]\nfailed".into(),
        };
        let s = render("P_1", 86_400 * 365, "https://m.example/", &[e]);
        assert!(
            s.starts_with("# P\\_1\n\nTimeline export · 1971-01-01 · 1 message\n"),
            "{s}"
        );
        assert!(s.contains("- 1970-01-01 00:00 UTC · A \\[x\\] \\<a@x.com\\> · Re: \\[ci\\] failed · [thread](https://m.example/threads/7)\n"), "{s}");
    }
}
