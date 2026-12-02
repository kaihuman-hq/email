//! Reply / forward bodies: Gmail-style quote (`On <date>, <who> wrote:` + `>` lines and an
//! HTML `blockquote.gmail_quote`) or forward block, appended after the user's text.
//!
//! Layout of an outgoing body (text and HTML alike):
//! `user text` → (signature slot, see [`assemble`]) → `quote or forward block`.

/// Which kind of answer the compose form produces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Reply,
    ReplyAll,
    Forward,
}

impl Mode {
    pub fn parse(s: &str) -> Self {
        match s {
            "all" => Self::ReplyAll,
            "forward" => Self::Forward,
            _ => Self::Reply,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Reply => "reply",
            Self::ReplyAll => "all",
            Self::Forward => "forward",
        }
    }
}

/// How much of the original goes along with a reply (a forward always carries it).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Quote {
    /// Whole original below the reply (Gmail default).
    #[default]
    Below,
    /// Only the text the user selected in the thread.
    Selection,
    None,
}

impl Quote {
    pub fn parse(s: &str) -> Self {
        match s {
            "selection" => Self::Selection,
            "none" => Self::None,
            _ => Self::Below,
        }
    }
}

/// The message being answered.
#[derive(Debug, Clone, Default)]
pub struct Original<'a> {
    pub from_name: &'a str,
    pub from_addr: &'a str,
    pub to: &'a [String],
    pub cc: &'a [String],
    pub subject: &'a str,
    /// Unix seconds.
    pub date: i64,
    pub text: &'a str,
    /// Sanitized HTML (as stored at ingest).
    pub html: Option<&'a str>,
    pub has_attachments: bool,
}

/// Quote or forward block, in both alternatives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quoted {
    pub text: String,
    pub html: String,
}

pub const ATTACHMENTS_NOTE: &str = "[Original attachments are not included.]";

const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// `Tue, 1 Dec 2026 at 10:00` in the browser's offset (`tz_min` east of UTC).
pub fn fmt_date(ts: i64, tz_min: i64) -> String {
    let t = ts + tz_min.clamp(-14 * 60, 14 * 60) * 60;
    let days = t.div_euclid(86_400);
    let (y, m, d) = crate::web::templates::civil(days);
    let secs = t.rem_euclid(86_400);
    let wd = WEEKDAYS[usize::try_from((days + 4).rem_euclid(7)).unwrap_or(0)];
    let mon = MONTHS[usize::try_from(m - 1).unwrap_or(0)];
    format!(
        "{wd}, {d} {mon} {y} at {:02}:{:02}",
        secs / 3600,
        secs % 3600 / 60
    )
}

/// `Maya Lin <maya@x.com>`, or the bare address.
pub fn who(name: &str, addr: &str) -> String {
    if name.trim().is_empty() {
        addr.to_string()
    } else {
        format!("{} <{addr}>", name.trim())
    }
}

/// `On Tue, 1 Dec 2026 at 10:00, Maya Lin <maya@x.com> wrote:`
pub fn attribution(o: &Original<'_>, tz_min: i64) -> String {
    format!(
        "On {}, {} wrote:",
        fmt_date(o.date, tz_min),
        who(o.from_name, o.from_addr)
    )
}

/// Every line prefixed with `> ` (blank lines become `>`).
pub fn quote_lines(body: &str) -> String {
    normalize(body)
        .lines()
        .map(|l| {
            if l.is_empty() {
                ">".to_string()
            } else {
                format!("> {l}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn normalize(s: &str) -> String {
    s.replace("\r\n", "\n").trim_end().to_string()
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Plain text as HTML (escaped, line breaks kept).
fn text_html(s: &str) -> String {
    esc(&normalize(s)).replace('\n', "<br>\n")
}

/// The quote or forward block for `mode` / `quote`. `edited` replaces the original body
/// (the user's selection, or the quote they edited in the form); it is plain text.
pub fn build(
    mode: Mode,
    quote: Quote,
    o: &Original<'_>,
    edited: Option<&str>,
    tz_min: i64,
) -> Option<Quoted> {
    let edited = edited.filter(|s| !s.trim().is_empty());
    let body_html = match (edited, o.html) {
        (Some(e), _) => text_html(e),
        (None, Some(h)) if !h.trim().is_empty() => h.to_string(),
        (None, _) => text_html(o.text),
    };
    let body_text = normalize(edited.unwrap_or(o.text));
    if mode == Mode::Forward {
        return Some(forward(o, &body_text, &body_html, tz_min));
    }
    match quote {
        Quote::None => None,
        Quote::Selection if edited.is_none() => None,
        Quote::Below | Quote::Selection => {
            let attr = attribution(o, tz_min);
            Some(Quoted {
                text: format!("{attr}\n\n{}", quote_lines(&body_text)),
                html: format!(
                    "<div class=\"gmail_quote\"><div dir=\"ltr\" class=\"gmail_attr\">{}<br></div>\
                     <blockquote class=\"gmail_quote\" style=\"margin:0px 0px 0px 0.8ex;\
                     border-left:1px solid rgb(204,204,204);padding-left:1ex\">{body_html}</blockquote></div>",
                    esc(&attr)
                ),
            })
        }
    }
}

fn forward(o: &Original<'_>, body_text: &str, body_html: &str, tz_min: i64) -> Quoted {
    let date = fmt_date(o.date, tz_min);
    let mut head = vec![
        "---------- Forwarded message ---------".to_string(),
        format!("From: {}", who(o.from_name, o.from_addr)),
        format!("Date: {date}"),
        format!("Subject: {}", o.subject),
        format!("To: {}", o.to.join(", ")),
    ];
    if !o.cc.is_empty() {
        head.push(format!("Cc: {}", o.cc.join(", ")));
    }
    let note = if o.has_attachments {
        format!("\n\n{ATTACHMENTS_NOTE}")
    } else {
        String::new()
    };
    let head_html = head.iter().map(|l| esc(l)).collect::<Vec<_>>().join("<br>");
    Quoted {
        text: format!("{}\n\n{body_text}{note}", head.join("\n")),
        html: format!(
            "<div class=\"gmail_quote\"><div dir=\"ltr\" class=\"gmail_attr\">{head_html}<br></div><br>{body_html}{}</div>",
            if o.has_attachments {
                format!("<p><i>{}</i></p>", esc(ATTACHMENTS_NOTE))
            } else {
                String::new()
            }
        ),
    }
}

/// Final text and HTML bodies: the user's part, then the quote.
///
/// Signature slot: a per-identity signature belongs between the user's part and the
/// quote (`-- \n<sig>` in text, a `div.gmail_signature` in HTML); add it where marked.
pub fn assemble(user_text: &str, user_html: &str, quoted: Option<&Quoted>) -> (String, String) {
    let mut text = user_text.trim_end().to_string();
    let mut html = user_html.trim_end().to_string();
    // ── signature slot (between the user's text and the quote) ──
    if let Some(q) = quoted {
        text.push_str("\n\n");
        text.push_str(&q.text);
        text.push('\n');
        html.push_str("\n<br>\n");
        html.push_str(&q.html);
    }
    (text, html)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn orig() -> (Vec<String>, Vec<String>) {
        (vec!["me@x.com".into()], vec!["bo@y.com".into()])
    }

    fn o<'a>(to: &'a [String], cc: &'a [String], html: Option<&'a str>, att: bool) -> Original<'a> {
        Original {
            from_name: "Maya Lin",
            from_addr: "maya@y.com",
            to,
            cc,
            subject: "Plans",
            // 2026-12-01 10:00 UTC, a Tuesday.
            date: 1_796_119_200,
            text: "Hi,\r\n\r\nLunch <Friday>?\r\n",
            html,
            has_attachments: att,
        }
    }

    #[test]
    fn date_uses_browser_offset() {
        assert_eq!(fmt_date(1_796_119_200, 0), "Tue, 1 Dec 2026 at 10:00");
        assert_eq!(fmt_date(1_796_119_200, 60), "Tue, 1 Dec 2026 at 11:00");
        assert_eq!(
            fmt_date(1_796_119_200, -11 * 60),
            "Mon, 30 Nov 2026 at 23:00"
        );
    }

    #[test]
    fn quote_below_is_gmail_style() {
        let (to, cc) = orig();
        let q = build(
            Mode::Reply,
            Quote::Below,
            &o(&to, &cc, None, false),
            None,
            0,
        )
        .unwrap();
        assert_eq!(
            q.text,
            "On Tue, 1 Dec 2026 at 10:00, Maya Lin <maya@y.com> wrote:\n\n> Hi,\n>\n> Lunch <Friday>?"
        );
        assert!(q.html.contains("class=\"gmail_attr\">On Tue, 1 Dec 2026 at 10:00, Maya Lin &lt;maya@y.com&gt; wrote:<br>"), "{}", q.html);
        assert!(
            q.html.contains("<blockquote class=\"gmail_quote\""),
            "{}",
            q.html
        );
        assert!(q.html.contains("Lunch &lt;Friday&gt;?"), "{}", q.html);
    }

    #[test]
    fn quote_below_keeps_original_html() {
        let (to, cc) = orig();
        let q = build(
            Mode::Reply,
            Quote::Below,
            &o(&to, &cc, Some("<p><b>Hi</b></p>"), false),
            None,
            0,
        )
        .unwrap();
        assert!(q.html.contains("<blockquote class=\"gmail_quote\" style=\"margin:0px 0px 0px 0.8ex;border-left:1px solid rgb(204,204,204);padding-left:1ex\"><p><b>Hi</b></p></blockquote>"), "{}", q.html);
    }

    #[test]
    fn selection_and_edit_replace_the_body() {
        let (to, cc) = orig();
        let m = o(&to, &cc, Some("<p>full</p>"), false);
        let q = build(Mode::ReplyAll, Quote::Selection, &m, Some("Lunch?"), 0).unwrap();
        assert!(q.text.ends_with("wrote:\n\n> Lunch?"), "{}", q.text);
        assert!(!q.html.contains("full"), "{}", q.html);
        // Selection without selected text: nothing to quote.
        assert_eq!(
            build(Mode::Reply, Quote::Selection, &m, Some("  "), 0),
            None
        );
    }

    #[test]
    fn no_quote_sends_only_the_reply() {
        let (to, cc) = orig();
        let q = build(Mode::Reply, Quote::None, &o(&to, &cc, None, false), None, 0);
        assert_eq!(q, None);
        let (t, h) = assemble("Sure!", "<p>Sure!</p>\n", q.as_ref());
        assert_eq!((t.as_str(), h.as_str()), ("Sure!", "<p>Sure!</p>"));
    }

    #[test]
    fn forward_has_header_block_and_attachment_note() {
        let (to, cc) = orig();
        let q = build(
            Mode::Forward,
            Quote::None,
            &o(&to, &cc, None, true),
            None,
            0,
        )
        .unwrap();
        assert!(q.text.starts_with(
            "---------- Forwarded message ---------\nFrom: Maya Lin <maya@y.com>\nDate: Tue, 1 Dec 2026 at 10:00\nSubject: Plans\nTo: me@x.com\nCc: bo@y.com\n\nHi,\n\nLunch <Friday>?"
        ), "{}", q.text);
        assert!(q.text.ends_with(ATTACHMENTS_NOTE), "{}", q.text);
        assert!(q.html.contains("Forwarded message"), "{}", q.html);
        assert!(q.html.contains(ATTACHMENTS_NOTE), "{}", q.html);
        let q = build(
            Mode::Forward,
            Quote::Below,
            &o(&to, &[], None, false),
            None,
            0,
        )
        .unwrap();
        assert!(
            !q.text.contains("Cc:") && !q.text.contains(ATTACHMENTS_NOTE),
            "{}",
            q.text
        );
    }

    #[test]
    fn assemble_puts_quote_after_user_text() {
        let q = Quoted {
            text: "On x wrote:\n\n> a".into(),
            html: "<div class=\"gmail_quote\">a</div>".into(),
        };
        let (t, h) = assemble("Yes\n", "<p>Yes</p>\n", Some(&q));
        assert_eq!(t, "Yes\n\nOn x wrote:\n\n> a\n");
        assert_eq!(h, "<p>Yes</p>\n<br>\n<div class=\"gmail_quote\">a</div>");
    }

    #[test]
    fn modes_parse() {
        assert_eq!(Mode::parse("all"), Mode::ReplyAll);
        assert_eq!(Mode::parse("forward").as_str(), "forward");
        assert_eq!(Mode::parse("x"), Mode::Reply);
        assert_eq!(Quote::parse("none"), Quote::None);
        assert_eq!(Quote::parse(""), Quote::Below);
    }
}
