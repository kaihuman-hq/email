//! Mock attachments (v17): threads 380-382 carry real MIME the fake IMAP worker serves for
//! `FetchRaw` (`raws`), and the stored attachment rows are derived from that same MIME.
//!
//! 380 invoice (PDF + xlsx), 381 screenshot (PNG), 382 files (zip + an HTML page, which the
//! download serves as `application/octet-stream`). gm_msgid = gm_thrid.

use std::collections::HashMap;

use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db, now_unix};
use email_server::imap::parse;
use mail_builder::MessageBuilder;

/// Smallest valid 1x1 PNG.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0xF0,
    0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99, 0x3D, 0x1D, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

const PDF: &[u8] = b"%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n\
2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n\
3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]>>endobj\n\
trailer<</Root 1 0 R>>\n%%EOF\n";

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

/// Raw MIME by gm_msgid, for the fake worker's `FetchRaw`.
pub fn raws() -> HashMap<i64, Vec<u8>> {
    DEMOS.iter().map(|d| (d.id, raw(d))).collect()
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
        Ok(())
    })?;
    Ok(())
}
