//! Search demo mails (threads 6100-6105, v21 WP-C): subject vs body hits, `Müller` / `Straße`,
//! words spread over two messages of one thread (ladder step 2), `Rechnung` for `invo rech`
//! (step 3), and recent searches.

use email_server::db::push::kv_set;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db, now_unix};
use email_server::workflow::Headers;

/// (thread, message, from name, from addr, subject, body, hours ago)
type M<'a> = (i64, i64, &'a str, &'a str, &'a str, &'a str, i64);

pub fn seed(db: &Db) -> anyhow::Result<()> {
    let msgs: [M; 7] = [
        (
            6100,
            1,
            "Petra Müller",
            "petra@mueller.example",
            "Straße sperrt am Freitag",
            "Die Straße vor dem Büro ist gesperrt. Bitte Homeoffice einplanen.",
            30,
        ),
        (
            6101,
            1,
            "Finance Team",
            "ap@acme.example",
            "Invoice 2026-114 overdue",
            "Please pay the invoice by Friday. The invoice total is 480 EUR.",
            52,
        ),
        (
            6102,
            1,
            "Lena Beispiel",
            "lena@sample.example",
            "Lunch on Thursday?",
            "Also, the invoice from last week is still open and I forgot to mention it.",
            20,
        ),
        (
            6103,
            1,
            "Omar Test",
            "omar@sample.example",
            "Launch plan",
            "Draft of the plan. Dates are not final.",
            90,
        ),
        (
            6103,
            2,
            "Lena Beispiel",
            "lena@sample.example",
            "Feedback from Lena",
            "Review comments are in the doc, thanks.",
            70,
        ),
        (
            6104,
            1,
            "Stadtwerke",
            "service@stadtwerke.example",
            "Ihre Rechnung für November",
            "Anbei die Rechnung. Betrag: 62,40 EUR.",
            100,
        ),
        (
            6105,
            1,
            "Mueller GmbH",
            "info@mueller-gmbh.example",
            "Angebot Müller & Söhne",
            "Wir senden Ihnen das Angebot für die Büromöbel.",
            150,
        ),
    ];
    db.with_conn(|c| {
        for (thr, n, name, addr, subj, body, ago) in msgs {
            let id = 800_000 + thr * 10 + n;
            upsert_message(
                c,
                &NewMessage {
                    gm_msgid: id,
                    gm_thrid: thr,
                    imap_uid: id as u32,
                    message_id_header: format!("<s{id}@demo.example>"),
                    from_addr: addr.into(),
                    from_name: name.into(),
                    to_addrs: vec!["Sam Example <me@example.com>".into()],
                    subject: subj.into(),
                    body_text: body.into(),
                    is_read: false,
                    received_at: now_unix() - ago * 3600,
                    headers: Headers::new(),
                    ..Default::default()
                },
                Container::NeedsAnswer,
            )?;
        }
        kv_set(
            c,
            "recent_q",
            r#"["invoice from:ap@acme.example","launch review","Strasse is:unread","has:attachment newer_than:30d","mueller"]"#,
        )?;
        Ok(())
    })?;
    Ok(())
}
