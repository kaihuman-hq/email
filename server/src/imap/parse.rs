//! MIME → text/HTML/ICS via mail-parser, HTML sanitized with ammonia.
//! Minimal version — the IMAP session extends it (spy-pixel stripping etc.).

use mail_parser::MimeHeaders;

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
    Some(ParsedMessage {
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
        body_text: msg.body_text(0).map(|t| t.into_owned()).unwrap_or_default(),
        body_html_clean: msg.body_html(0).map(|h| sanitize_html(&h)),
        has_attachments: msg.attachment_count() > 0,
        has_ics: msg
            .parts
            .iter()
            .any(|p| p.is_content_type("text", "calendar")),
        list_unsubscribe: msg.header("List-Unsubscribe").is_some(),
    })
}

/// Sanitize untrusted HTML (ammonia defaults).
pub fn sanitize_html(html: &str) -> String {
    ammonia::clean(html)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_basic() {
        let raw = b"From: Ann <ann@x.com>\r\nTo: me@y.com\r\nSubject: Hi\r\nMessage-ID: <m1@x.com>\r\nList-Unsubscribe: <mailto:u@x.com>\r\n\r\nHello there\r\n";
        let p = parse(raw).unwrap();
        assert_eq!(p.from_addr, "ann@x.com");
        assert_eq!(p.from_name, "Ann");
        assert_eq!(p.message_id, "<m1@x.com>");
        assert_eq!(p.to_addrs, vec!["me@y.com"]);
        assert!(p.body_text.contains("Hello there"));
        assert!(p.list_unsubscribe);
        assert!(sanitize_html("<script>x</script><b>ok</b>").contains("<b>ok</b>"));
    }
}
