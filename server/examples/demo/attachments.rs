//! Mock attachments (v17): threads 380-382 carry real MIME the fake IMAP worker serves for
//! `FetchRaw` (`raws`), and the stored attachment rows are derived from that same MIME.
//!
//! 380 invoice (PDF + xlsx), 381 screenshot (PNG), 382 files (zip + an HTML page, which the
//! download serves as `application/octet-stream`), 383 a mail to myself in Apple Mail style
//! (PDF as a named `inline` part between two HTML parts). gm_msgid = gm_thrid.

use std::collections::HashMap;

use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db, now_unix};
use email_server::imap::parse;
use mail_builder::MessageBuilder;

/// A small "screenshot" of a layout bug (480x300).
const PNG: &[u8] = include_bytes!("files/layout-bug.png");

/// A one-page invoice with text (Helvetica, no embedded fonts).
const PDF: &[u8] = include_bytes!("files/invoice.pdf");

/// Kick-off notes in Markdown.
const MD: &[u8] = include_bytes!("files/notes.md");

struct Demo {
    id: i64,
    from: (&'static str, &'static str),
    subject: &'static str,
    body: &'static str,
    ago_h: i64,
    files: &'static [(&'static str, &'static str, &'static [u8])],
}

const DEMOS: &[Demo] = &[
    Demo {
        id: 380,
        from: ("Lena Brandt", "lena@brandt-design.example"),
        subject: "Invoice 2026-114 and the cost sheet",
        body: "Hi, the invoice is attached as PDF, the cost breakdown as a spreadsheet.",
        ago_h: 5,
        files: &[
            ("application/pdf", "Invoice 2026-114.pdf", PDF),
            (
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                "Kosten Übersicht.xlsx",
                b"PK\x03\x04 demo spreadsheet",
            ),
            ("text/markdown", "Kick-off notes.md", MD),
        ],
    },
    Demo {
        id: 381,
        from: ("Omar Haddad", "omar@haddad.example"),
        subject: "Screenshot of the layout bug",
        body: "Here is what I see on the narrow viewport.",
        ago_h: 9,
        files: &[("image/png", "layout-bug.png", PNG)],
    },
    Demo {
        id: 382,
        from: ("Priya Nair", "priya@nair.example"),
        subject: "Project files (zip + preview page)",
        body: "Zip of the sources, plus the HTML preview (it is only ever offered as a download).",
        ago_h: 30,
        files: &[
            (
                "application/zip",
                "sources.zip",
                b"PK\x05\x06\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0",
            ),
            (
                "text/html",
                "preview.html",
                b"<h1>Preview</h1><script>alert(1)</script>",
            ),
        ],
    },
];

fn raw(d: &Demo) -> Vec<u8> {
    let mut b = MessageBuilder::new()
        .from((d.from.0, d.from.1))
        .to("me@example.com")
        .subject(d.subject)
        .message_id(format!("demo-att-{}@example.org", d.id))
        .text_body(d.body);
    for (ct, name, bytes) in d.files {
        b = b.attachment(*ct, *name, bytes.to_vec());
    }
    b.write_to_vec().unwrap_or_default()
}

const APPLE_ID: i64 = 383;
const APPLE_SUBJECT: &str = "Schlüsseldienst West, Rechnung";

/// Apple Mail / iOS: a PDF dropped into the body is `Content-Disposition: inline` and the
/// body is split into HTML parts around it.
fn raw_apple() -> Vec<u8> {
    let mut v = format!(
        "From: Me <me@example.com>\r\nTo: me@example.com\r\nSubject: {APPLE_SUBJECT}\r\n\
Message-ID: <demo-att-{APPLE_ID}@example.org>\r\nMIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"Apple-Mail-1\"\r\n\r\n\
--Apple-Mail-1\r\nContent-Type: text/html; charset=utf-8\r\n\r\n\
<html><body><div><br></div></body></html>\r\n\
--Apple-Mail-1\r\nContent-Type: application/pdf; name=\"Rechnung Schluesseldienst.pdf\"\r\n\
Content-Disposition: inline; filename=\"Rechnung Schluesseldienst.pdf\"\r\n\
Content-Transfer-Encoding: binary\r\n\r\n"
    )
    .into_bytes();
    v.extend_from_slice(PDF);
    v.extend_from_slice(
        b"\r\n--Apple-Mail-1\r\nContent-Type: text/html; charset=utf-8\r\n\r\n\
<html><body><div><br></div></body></html>\r\n--Apple-Mail-1--\r\n",
    );
    v
}

/// Raw MIME by gm_msgid, for the fake worker's `FetchRaw`.
pub fn raws() -> HashMap<i64, Vec<u8>> {
    let mut m: HashMap<i64, Vec<u8>> = DEMOS.iter().map(|d| (d.id, raw(d))).collect();
    m.insert(APPLE_ID, raw_apple());
    m
}

pub fn seed(db: &Db) -> anyhow::Result<()> {
    db.with_conn(|c| {
        for d in DEMOS {
            let parsed = parse::parse(&raw(d)).unwrap_or_default();
            let m = NewMessage {
                gm_msgid: d.id,
                gm_thrid: d.id,
                imap_uid: d.id as u32,
                message_id_header: format!("<demo-att-{}@example.org>", d.id),
                from_addr: d.from.1.into(),
                from_name: d.from.0.into(),
                to_addrs: vec!["me@example.com".into()],
                subject: d.subject.into(),
                body_text: d.body.into(),
                labels: vec!["\\Inbox".into()],
                has_attachments: true,
                received_at: now_unix() - d.ago_h * 3600,
                ..Default::default()
            };
            upsert_message(c, &m, Container::NeedsAnswer)?;
            let list: Vec<_> = parsed
                .attachments
                .into_iter()
                .filter(parse::is_downloadable)
                .collect();
            email_server::db::attachments::set(c, d.id, &list)?;
        }
        let parsed = parse::parse(&raw_apple()).unwrap_or_default();
        let m = NewMessage {
            gm_msgid: APPLE_ID,
            gm_thrid: APPLE_ID,
            imap_uid: APPLE_ID as u32,
            message_id_header: format!("<demo-att-{APPLE_ID}@example.org>"),
            from_addr: "me@example.com".into(),
            from_name: "Me".into(),
            to_addrs: vec!["me@example.com".into()],
            subject: APPLE_SUBJECT.into(),
            body_text: parsed.body_text.clone(),
            body_html_clean: parsed.body_html_clean.clone(),
            labels: vec!["\\Sent".into()],
            has_attachments: parsed.has_attachments,
            received_at: now_unix() - 2 * 3600,
            ..Default::default()
        };
        upsert_message(c, &m, Container::Done)?;
        let list: Vec<_> = parsed
            .attachments
            .into_iter()
            .filter(parse::is_downloadable)
            .collect();
        email_server::db::attachments::set(c, APPLE_ID, &list)?;
        Ok(())
    })?;
    Ok(())
}
