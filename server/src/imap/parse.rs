//! MIME → text/HTML/ICS via mail-parser, HTML sanitized with ammonia.
//!
//! Sanitizer policy (spec §7.4): scripts, event handlers, forms, `<style>` blocks and
//! `<link>`s are removed; external `<img src>` is moved to `data-src` with a
//! transparent placeholder (spy pixels never load until the user opts in);
//! `cid:` and `data:` images are kept; CSS `url(...)` to remote hosts is neutered.

use std::borrow::Cow;
use std::sync::LazyLock;

use mail_parser::{MessagePart, MimeHeaders};

/// Metadata of one attachment (content is re-fetched from IMAP on demand).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AttachmentMeta {
    pub filename: String,
    pub content_type: String,
    pub size: usize,
    /// `Content-ID` without angle brackets (target of `cid:` references).
    pub content_id: Option<String>,
    pub inline: bool,
}

/// Parsed content of one RFC 5322 message.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedMessage {
    pub message_id: String,
    pub in_reply_to: Option<String>,
    pub references: Option<String>,
    pub from_addr: String,
    pub from_name: String,
    pub to_addrs: Vec<String>,
    pub cc_addrs: Vec<String>,
    pub subject: String,
    pub body_text: String,
    pub body_html_clean: Option<String>,
    pub has_attachments: bool,
    pub has_ics: bool,
    pub list_unsubscribe: bool,
    /// `Date:` header as Unix seconds.
    pub date: Option<i64>,
    pub attachments: Vec<AttachmentMeta>,
    /// First `text/calendar` part (Phase 3 calendar handling).
    pub ics: Option<String>,
    /// Top-level headers for grouping / rules (see `workflow::collect_headers`).
    pub headers: crate::workflow::Headers,
}

/// Parse raw message bytes. `None` if unparseable.
pub fn parse(raw: &[u8]) -> Option<ParsedMessage> {
    let msg = mail_parser::MessageParser::default().parse(raw)?;
    let first_addr = |a: Option<&mail_parser::Address>| {
        a.and_then(|a| a.first())
            .map(|a| {
                (
                    a.address().unwrap_or_default().to_string(),
                    a.name().unwrap_or_default().to_string(),
                )
            })
            .unwrap_or_default()
    };
    let all_addrs = |a: Option<&mail_parser::Address>| -> Vec<String> {
        a.map(|a| {
            a.iter()
                .filter_map(|x| x.address().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
    };
    let (from_addr, from_name) = first_addr(msg.from());

    let html = joined_html(&msg);
    let attachments = attachment_list(&msg, html.as_deref());
    let ics_part = msg.parts.iter().find(|p| is_ics(p));
    let raw_msg = msg.raw_message();
    let headers = crate::workflow::collect_headers(msg.headers().iter().filter_map(|h| {
        let bytes = raw_msg.get(h.offset_start as usize..h.offset_end as usize)?;
        Some((h.name.as_str(), std::str::from_utf8(bytes).ok()?))
    }));
    Some(ParsedMessage {
        headers,
        message_id: msg
            .message_id()
            .map(|m| format!("<{m}>"))
            .unwrap_or_default(),
        in_reply_to: msg.in_reply_to().as_text().map(|m| format!("<{m}>")),
        references: msg.references().as_text_list().map(|l| {
            l.iter()
                .map(|r| format!("<{r}>"))
                .collect::<Vec<_>>()
                .join(" ")
        }),
        from_addr,
        from_name,
        to_addrs: all_addrs(msg.to()),
        cc_addrs: all_addrs(msg.cc()),
        subject: msg.subject().unwrap_or_default().to_string(),
        body_text: joined_text(&msg),
        body_html_clean: html.map(|h| sanitize_html(&h)),
        has_attachments: attachments.iter().any(|a| !a.inline),
        has_ics: ics_part.is_some(),
        list_unsubscribe: msg.header("List-Unsubscribe").is_some(),
        date: msg.date().map(|d| d.to_timestamp()),
        ics: ics_part.map(|p| String::from_utf8_lossy(p.contents()).into_owned()),
        attachments,
    })
}

/// Every HTML body part in order (Apple Mail splits the body around inline files).
fn joined_html(msg: &mail_parser::Message<'_>) -> Option<String> {
    let parts: Vec<_> = (0..msg.html_body_count())
        .filter_map(|i| msg.body_html(i))
        .collect();
    (!parts.is_empty()).then(|| parts.concat())
}

/// Every text body part in order.
fn joined_text(msg: &mail_parser::Message<'_>) -> String {
    let parts: Vec<_> = (0..msg.text_body_count())
        .filter_map(|i| msg.body_text(i))
        .collect();
    parts.join("\n")
}

/// Attachment metadata; a part counts as `inline` only when the HTML body shows it
/// (an image referenced by `cid:`). Named inline files the body never shows (Apple Mail
/// PDFs, unreferenced photos) are attachments.
fn attachment_list(msg: &mail_parser::Message<'_>, html: Option<&str>) -> Vec<AttachmentMeta> {
    msg.attachments()
        .map(|p| {
            let mut m = attachment_meta(p);
            m.inline = m.inline && shown_in_body(&m, html);
            m
        })
        .collect()
}

fn shown_in_body(m: &AttachmentMeta, html: Option<&str>) -> bool {
    if m.filename.is_empty() {
        return true;
    }
    match (m.content_id.as_deref(), html) {
        (Some(cid), Some(h)) => {
            m.content_type.starts_with("image/") && h.contains(&format!("cid:{cid}"))
        }
        _ => false,
    }
}

fn is_ics(p: &MessagePart<'_>) -> bool {
    p.is_content_type("text", "calendar")
        || p.is_content_type("application", "ics")
        || p.attachment_name()
            .is_some_and(|n| n.to_ascii_lowercase().ends_with(".ics"))
}

fn attachment_meta(p: &MessagePart<'_>) -> AttachmentMeta {
    let content_type = p
        .content_type()
        .map(|ct| match ct.subtype() {
            Some(sub) => format!("{}/{}", ct.ctype(), sub),
            None => ct.ctype().to_string(),
        })
        .unwrap_or_else(|| "application/octet-stream".into())
        .to_ascii_lowercase();
    let content_id = p
        .content_id()
        .map(|c| c.trim_matches(|ch| ch == '<' || ch == '>').to_string());
    let disposition = p
        .content_disposition()
        .map(|d| d.ctype().to_ascii_lowercase());
    let explicit_inline = disposition.as_deref() == Some("inline");
    let explicit_attachment = disposition.as_deref() == Some("attachment");
    AttachmentMeta {
        filename: p.attachment_name().unwrap_or_default().to_string(),
        content_type,
        size: p.contents().len(),
        inline: explicit_inline || (content_id.is_some() && !explicit_attachment),
        content_id,
    }
}

/// Shown in the thread and downloadable: a named, non-inline part.
pub fn is_downloadable(a: &AttachmentMeta) -> bool {
    !a.inline && !a.filename.is_empty()
}

/// The downloadable attachments of a raw message with their bytes, in order. The position in
/// this list is the download index (same filter as `message_attachments` at ingest).
pub fn attachments(raw: &[u8]) -> Vec<(AttachmentMeta, Vec<u8>)> {
    let Some(msg) = mail_parser::MessageParser::default().parse(raw) else {
        return Vec::new();
    };
    let html = joined_html(&msg);
    attachment_list(&msg, html.as_deref())
        .into_iter()
        .zip(msg.attachments())
        .filter(|(m, _)| is_downloadable(m))
        .map(|(m, p)| (m, p.contents().to_vec()))
        .collect()
}

/// The MIME part whose `Content-ID` (brackets stripped) equals `cid`, inline parts included.
pub fn inline_part(raw: &[u8], cid: &str) -> Option<(AttachmentMeta, Vec<u8>)> {
    let msg = mail_parser::MessageParser::default().parse(raw)?;
    msg.parts.iter().find_map(|p| {
        let m = attachment_meta(p);
        (m.content_id.as_deref() == Some(cid)).then(|| (m, p.contents().to_vec()))
    })
}

/// 1x1 transparent GIF used in place of blocked remote images.
pub const IMG_PLACEHOLDER: &str =
    "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";

static CLEANER: LazyLock<ammonia::Builder<'static>> = LazyLock::new(|| base_cleaner(false));

/// Render-time scrub for the sandboxed message frame: same rules as ingest, but keeps the
/// `data-src` of blocked images. Stored HTML never reaches `srcdoc` with active content.
static FRAME_CLEANER: LazyLock<ammonia::Builder<'static>> = LazyLock::new(|| base_cleaner(true));

/// Strip anything executable (scripts, `on*` handlers, `javascript:` URLs) from stored HTML.
pub fn scrub_for_frame(html: &str) -> String {
    FRAME_CLEANER.clean(html).to_string()
}

fn base_cleaner(keep_data_src: bool) -> ammonia::Builder<'static> {
    let mut b = ammonia::Builder::default();
    if keep_data_src {
        b.add_tag_attributes("img", ["data-src"]);
    }
    b.add_url_schemes(["cid", "data"])
        .url_relative(ammonia::UrlRelative::Deny)
        .add_generic_attributes([
            "style",
            "align",
            "valign",
            "width",
            "height",
            "bgcolor",
            "border",
            "cellpadding",
            "cellspacing",
            "color",
            "dir",
        ])
        .attribute_filter(filter_attribute);
    b
}

fn filter_attribute<'u>(element: &str, attribute: &str, value: &'u str) -> Option<Cow<'u, str>> {
    let lower = value.trim_start().to_ascii_lowercase();
    match attribute {
        // `data:` is only for images; never as a link/other URL target.
        "href" if !href_allowed(&lower) => None,
        "cite" | "action" if lower.starts_with("data:") => None,
        "src" if element != "img" && lower.starts_with("data:") => None,
        "style" => clean_style(value),
        _ => Some(Cow::Borrowed(value)),
    }
}

/// Links: `http(s):` and `mailto:` only (no relative, `cid:`, `data:`, protocol-relative).
fn href_allowed(lower: &str) -> bool {
    ["http:", "https:", "mailto:"]
        .iter()
        .any(|p| lower.starts_with(p))
}

/// Inline CSS is dropped whole when it could load anything: CSS escapes (`\75rl(`), `url(`,
/// `image-set(`, `@import`, `expression(`. No escape decoding is attempted.
fn clean_style(value: &str) -> Option<Cow<'_, str>> {
    let lower = value.to_ascii_lowercase();
    let bad = [
        "\\",
        "url(",
        "image-set",
        "@import",
        "expression(",
        "-moz-binding",
    ];
    if bad.iter().any(|b| lower.contains(b)) {
        return None;
    }
    Some(Cow::Borrowed(value))
}

/// Sanitize untrusted HTML and block remote images.
pub fn sanitize_html(html: &str) -> String {
    let clean = CLEANER.clean(html).to_string();
    block_remote_images(&clean)
}

/// Only `cid:` and `data:image/*` may stay in `img src`; everything else is deferred.
fn is_safe_img_src(v: &str) -> bool {
    let v = v.trim().to_ascii_lowercase();
    v.starts_with("cid:") || v.starts_with("data:image/")
}

/// Rewrite `<img src="http…">` → `<img src="PLACEHOLDER" data-src="http…">`.
///
/// Operates on ammonia's normalized serialization: attributes are double-quoted,
/// text `<` is escaped, comments are gone. Tags are tokenized with quote
/// tracking so `>` / `<img` inside attribute values are not misread.
pub fn block_remote_images(html: &str) -> String {
    let mut out = String::with_capacity(html.len() + 64);
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let tag_and_after = &rest[start..];
        let end = tag_end(tag_and_after).unwrap_or(tag_and_after.len());
        let tag = &tag_and_after[..end];
        if tag.len() > 4 && tag[..4].eq_ignore_ascii_case("<img") {
            out.push_str(&rewrite_img(tag));
        } else {
            out.push_str(tag);
        }
        rest = &tag_and_after[end..];
    }
    out.push_str(rest);
    out
}

/// Byte index just past the closing `>` of the tag starting at `s[0] == '<'`.
fn tag_end(s: &str) -> Option<usize> {
    let mut quote: Option<char> = None;
    for (i, c) in s.char_indices().skip(1) {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '>') => return Some(i + 1),
            _ => {}
        }
    }
    None
}

fn rewrite_img(tag: &str) -> String {
    const SRC: &str = " src=\"";
    let Some(i) = tag.find(SRC) else {
        return tag.to_string();
    };
    let val_start = i + SRC.len();
    let Some(len) = tag[val_start..].find('"') else {
        return tag.to_string();
    };
    let url = &tag[val_start..val_start + len];
    if is_safe_img_src(url) {
        return tag.to_string();
    }
    if tag.contains(" data-src=\"") {
        return format!(
            "{} src=\"{IMG_PLACEHOLDER}\"{}",
            &tag[..i],
            &tag[val_start + len + 1..]
        );
    }
    format!(
        "{} src=\"{IMG_PLACEHOLDER}\" data-src=\"{url}\"{}",
        &tag[..i],
        &tag[val_start + len + 1..]
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn inline_part_finds_content_id_case_sensitively() {
        let raw = mail_builder::MessageBuilder::new()
            .from("a@x.example")
            .to("b@y.example")
            .subject("s")
            .html_body("<img src=\"cid:Logo\">")
            .inline("image/png", "Logo", b"png".to_vec())
            .write_to_vec()
            .unwrap();
        let (m, bytes) = inline_part(&raw, "Logo").unwrap();
        assert_eq!(m.content_type, "image/png");
        assert_eq!(bytes, b"png");
        assert!(inline_part(&raw, "logo").is_none());
        assert!(inline_part(&raw, "nope").is_none());
    }

    /// Apple Mail / iOS: a PDF dropped into the body is a named `inline` part of
    /// multipart/mixed, often with no text around it.
    pub(crate) const APPLE_INLINE_PDF: &[u8] = b"From: me@x.example\r\n\
To: me@x.example\r\n\
Subject: Schluesseldienst\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"M\"\r\n\
\r\n\
--M\r\n\
Content-Type: text/html; charset=utf-8\r\n\
\r\n\
<html><body><div>Hallo</div></body></html>\r\n\
--M\r\n\
Content-Type: application/pdf; name=\"Rechnung.pdf\"\r\n\
Content-Disposition: inline; filename=\"Rechnung.pdf\"\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
JVBERi0=\r\n\
--M\r\n\
Content-Type: image/jpeg; name=\"photo.jpg\"\r\n\
Content-Disposition: inline; filename=\"photo.jpg\"\r\n\
Content-ID: <ph1>\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
/9j/\r\n\
--M\r\n\
Content-Type: text/html; charset=utf-8\r\n\
\r\n\
<html><body><div>Gruss</div></body></html>\r\n\
--M--\r\n";

    #[test]
    fn named_inline_parts_not_shown_in_the_body_are_attachments() {
        let p = parse(APPLE_INLINE_PDF).unwrap();
        assert!(p.has_attachments);
        let shown: Vec<&str> = p
            .attachments
            .iter()
            .filter(|a| is_downloadable(a))
            .map(|a| a.filename.as_str())
            .collect();
        assert_eq!(shown, ["Rechnung.pdf", "photo.jpg"]);
        let l = attachments(APPLE_INLINE_PDF);
        let names: Vec<&str> = l.iter().map(|(m, _)| m.filename.as_str()).collect();
        assert_eq!(names, shown);
        let html = p.body_html_clean.unwrap();
        assert!(html.contains("Hallo") && html.contains("Gruss"), "{html}");
    }

    #[test]
    fn cid_images_used_by_the_html_stay_inline() {
        let p = parse(MULTIPART).unwrap();
        let logo = p
            .attachments
            .iter()
            .find(|a| a.content_id.as_deref() == Some("logo1"));
        assert!(logo.unwrap().inline);
    }

    #[test]
    fn attachments_lists_named_non_inline_parts_in_order_with_bytes() {
        let raw = mail_builder::MessageBuilder::new()
            .from("a@x.example")
            .to("b@y.example")
            .subject("s")
            .text_body("hi")
            .attachment("application/pdf", "a.pdf", b"%PDF".to_vec())
            .inline("image/png", "logo-cid", b"png".to_vec())
            .attachment("text/plain", "b.txt", b"bee".to_vec())
            .write_to_vec()
            .unwrap();
        let l = attachments(&raw);
        let names: Vec<&str> = l.iter().map(|(m, _)| m.filename.as_str()).collect();
        assert_eq!(names, ["a.pdf", "b.txt"]);
        assert_eq!(l[1].1, b"bee");
        assert_eq!(l[0].0.content_type, "application/pdf");
        assert!(attachments(b"").is_empty());
    }

    #[test]
    fn parses_basic() {
        let raw = b"From: Ann <ann@x.com>\r\nTo: me@y.com\r\nSubject: Hi\r\nMessage-ID: <m1@x.com>\r\nDate: Tue, 1 Jul 2025 10:00:00 +0000\r\nList-Unsubscribe: <mailto:u@x.com>\r\n\r\nHello there\r\n";
        let p = parse(raw).unwrap();
        assert_eq!(p.from_addr, "ann@x.com");
        assert_eq!(p.from_name, "Ann");
        assert_eq!(p.message_id, "<m1@x.com>");
        assert_eq!(p.to_addrs, vec!["me@y.com"]);
        assert!(p.body_text.contains("Hello there"));
        assert!(p.list_unsubscribe);
        assert_eq!(p.date, Some(1_751_364_000));
        assert!(!p.has_attachments && !p.has_ics);
        assert_eq!(p.headers.get("subject").map(String::as_str), Some("Hi"));
        assert_eq!(
            p.headers.get("list-unsubscribe").map(String::as_str),
            Some("<mailto:u@x.com>")
        );
    }

    #[test]
    fn keeps_github_headers() {
        let raw = b"From: GitHub <notifications@github.com>\r\nTo: me@y.com\r\nSubject: [o/r] PR (#1)\r\n\
List-ID: o/r <r.o.github.com>\r\nX-GitHub-Reason: review_requested\r\n\
Received: from x\r\n by y\r\n\r\nbody\r\n";
        let p = parse(raw).unwrap();
        assert_eq!(p.headers["list-id"], "o/r <r.o.github.com>");
        assert_eq!(p.headers["x-github-reason"], "review_requested");
        assert!(!p.headers.contains_key("received"));
    }

    const MULTIPART: &[u8] = b"From: Bob <bob@corp.com>\r\n\
To: me@y.com, other@y.com\r\n\
Cc: cc@y.com\r\n\
Subject: =?UTF-8?Q?Meeting_=E2=9C=93?=\r\n\
Message-ID: <m2@corp.com>\r\n\
In-Reply-To: <m1@x.com>\r\n\
References: <m0@x.com> <m1@x.com>\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"OUT\"\r\n\
\r\n\
--OUT\r\n\
Content-Type: multipart/related; boundary=\"REL\"\r\n\
\r\n\
--REL\r\n\
Content-Type: multipart/alternative; boundary=\"ALT\"\r\n\
\r\n\
--ALT\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
\r\n\
Plain body\r\n\
--ALT\r\n\
Content-Type: text/html; charset=utf-8\r\n\
\r\n\
<p onclick=\"evil()\">Hi<script>alert(1)</script><img src=\"cid:logo1\"><img src=\"https://t.example/p.gif?u=1\" width=\"1\"></p>\r\n\
--ALT--\r\n\
--REL\r\n\
Content-Type: image/png\r\n\
Content-ID: <logo1>\r\n\
Content-Disposition: inline\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
iVBORw0KGgo=\r\n\
--REL--\r\n\
--OUT\r\n\
Content-Type: text/calendar; method=REQUEST; charset=utf-8\r\n\
Content-Disposition: attachment; filename=\"invite.ics\"\r\n\
\r\n\
BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n\
--OUT\r\n\
Content-Type: application/pdf; name=\"doc.pdf\"\r\n\
Content-Disposition: attachment; filename=\"doc.pdf\"\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
JVBERi0=\r\n\
--OUT--\r\n";

    #[test]
    fn parses_multipart_fixture() {
        let p = parse(MULTIPART).unwrap();
        assert_eq!(p.subject, "Meeting ✓");
        assert_eq!(p.cc_addrs, vec!["cc@y.com"]);
        assert_eq!(p.to_addrs.len(), 2);
        assert_eq!(p.in_reply_to.as_deref(), Some("<m1@x.com>"));
        assert_eq!(p.references.as_deref(), Some("<m0@x.com> <m1@x.com>"));
        assert!(p.body_text.contains("Plain body"));
        assert!(p.has_ics);
        assert!(p.ics.as_deref().unwrap().contains("BEGIN:VCALENDAR"));
        assert!(p.has_attachments);
        let pdf = p
            .attachments
            .iter()
            .find(|a| a.filename == "doc.pdf")
            .unwrap();
        assert_eq!(pdf.content_type, "application/pdf");
        assert!(!pdf.inline);
        let logo = p
            .attachments
            .iter()
            .find(|a| a.content_id.as_deref() == Some("logo1"))
            .unwrap();
        assert!(logo.inline);

        let html = p.body_html_clean.unwrap();
        assert!(!html.contains("script") && !html.contains("alert"));
        assert!(!html.contains("onclick"));
        assert!(html.contains("src=\"cid:logo1\""));
        assert!(html.contains("data-src=\"https://t.example/p.gif?u=1\""));
        assert!(!html.contains(" src=\"https://"));
    }

    #[test]
    fn frame_scrub_drops_active_content_keeps_blocked_images() {
        let stored = r#"<p onclick="x()">a</p><script>alert(1)</script><a href="javascript:alert(2)">l</a><img src="data:image/gif;base64,AAA" data-src="https://t.example/p.gif" onerror="y()">"#;
        let out = scrub_for_frame(stored);
        for bad in ["<script", "onclick", "onerror", "javascript:"] {
            assert!(!out.contains(bad), "{bad}: {out}");
        }
        assert!(
            out.contains(r#"data-src="https://t.example/p.gif""#),
            "{out}"
        );
    }

    #[test]
    fn sanitizer_blocks_pixels_and_scripts() {
        let out = sanitize_html(
            r#"<div onload="x()"><script>steal()</script><img alt="a>b" src="http://spy.io/o.png"><img src="data:image/png;base64,AAA"><a href="data:text/html,x">l</a><a href="https://ok.io">ok</a></div>"#,
        );
        assert!(!out.contains("steal") && !out.contains("onload"));
        assert!(out.contains(&format!(
            "src=\"{IMG_PLACEHOLDER}\" data-src=\"http://spy.io/o.png\""
        )));
        assert!(out.contains("src=\"data:image/png;base64,AAA\""));
        assert!(!out.contains("data:text/html"));
        assert!(out.contains("href=\"https://ok.io\""));
        assert!(out.contains("rel=\"noopener noreferrer\""));
    }

    #[test]
    fn sanitizer_handles_tricky_markup() {
        // `<img` inside an attribute value must not be rewritten; protocol-relative is remote.
        let out =
            sanitize_html(r#"<p title="<img src=&quot;x&quot;>">t</p><img src="//cdn.io/a.gif">"#);
        // Relative (incl. protocol-relative) URLs are denied outright.
        assert!(
            !out.contains("cdn.io") && !out.contains("<img src=\"x"),
            "{out}"
        );
        assert_eq!(out.matches("data-src").count(), 0);
    }

    #[test]
    fn sanitizer_neuters_css_urls() {
        let out = sanitize_html(
            r#"<div style="background:url('https://spy.io/bg.png');color:red">x</div><p style="background:url(cid:bg)">y</p><style>@import url(https://x)</style><link rel="stylesheet" href="https://x">"#,
        );
        assert!(!out.contains("https://spy.io") || out.contains("blocked("));
        assert!(!out.contains("url('https"));
        assert!(!out.contains("url("));
        assert!(sanitize_html(r#"<p style="color:red">x</p>"#).contains("color:red"));
        assert!(!out.contains("@import") && !out.contains("<link"));
        assert_eq!(
            clean_style("background-image:image-set(\"a.png\" 1x)"),
            None
        );
    }

    #[test]
    fn round1_vectors_cannot_load_remotely() {
        let imgs = [
            r#"<img src="\\evil.example/p.gif">"#,
            r#"<img src="/\evil.example/p.gif">"#,
            "<img src=\"ht\ntps://evil.example/p.gif\">",
            r#"<img src="/relative.gif">"#,
            r#"<img src="ftp://evil.example/p.gif">"#,
            r#"<img src="HTTPS://evil.example/p.gif">"#,
        ];
        for h in imgs {
            let out = sanitize_html(h);
            let img = out.split("<img").nth(1).unwrap_or_default();
            assert!(
                !img.contains(" src=\"\\")
                    && !img.contains(" src=\"/")
                    && !img.contains(" src=\"h"),
                "{h} -> {out}"
            );
            assert!(!img.contains(" src=\"f"), "{h} -> {out}");
        }
        let styles = [
            r"background:\75rl(https://evil.example/a)",
            r"background:\69mage-set('https://evil.example/a' 1x)",
            "background:url(https://evil.example/a)",
            "background:url(cid:x)",
            "background:IMAGE-SET('a' 1x)",
            "background:x;@import 'https://evil.example'",
        ];
        for st in styles {
            let out = sanitize_html(&format!(r#"<p style="{st}">x</p>"#));
            assert!(!out.contains("style="), "{st} -> {out}");
        }
        for h in [
            r#"<a href="/export/all">x</a>"#,
            r#"<a href="//evil.example">x</a>"#,
            r#"<a href="cid:1">x</a>"#,
            r#"<a href="data:text/html,x">x</a>"#,
            "<a href=\"ht\ntps://x\">x</a>",
        ] {
            let out = sanitize_html(h);
            assert!(!out.contains("href="), "{h} -> {out}");
        }
        let ok = sanitize_html(r#"<a href="mailto:a@b.c">m</a><a href="http://h.io">h</a>"#);
        assert!(
            ok.contains("mailto:a@b.c") && ok.contains("http://h.io"),
            "{ok}"
        );
        let cid = sanitize_html(r#"<img src="cid:1"><img src="data:image/png;base64,AA">"#);
        assert!(
            cid.contains(r#"src="cid:1""#) && cid.contains("data:image/png"),
            "{cid}"
        );
    }
}
