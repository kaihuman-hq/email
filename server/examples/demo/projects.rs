//! Projects (docs/plans/projects-plan.md): three projects with mail in every container, a To
//! do, a snoozed thread and mail I sent; one nested `Projects/Studio/Web` label and one label
//! that exists only in Gmail (a `gmail_labels` row, no job). Threads 9500-9540 (my replies 9541-9546, older Acme mail 9550-9599), fake
//! `*.example` people.

use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db, attachments, now_unix, projects, workflow as wf};
use email_server::imap::parse::AttachmentMeta;

struct T {
    id: i64,
    c: Container,
    who: (&'static str, &'static str),
    subject: &'static str,
    project: &'static [&'static str],
    ago: i64,
    /// Extra Gmail labels (`To do`, `\Sent`).
    extra: &'static [&'static str],
    unread: bool,
}

const ME: &str = "me@example.com";

fn mail(c: &mut rusqlite::Connection, t: &T) -> email_server::db::DbResult<()> {
    let mine = t.extra.contains(&"\\Sent");
    let mut labels: Vec<String> = t.project.iter().map(|p| projects::label_of(p)).collect();
    labels.extend(t.extra.iter().map(|l| l.to_string()));
    let (from_name, from_addr, to) = if mine {
        ("Me", ME, vec![t.who.1.to_string()])
    } else {
        (t.who.0, t.who.1, vec![ME.to_string()])
    };
    let m = NewMessage {
        gm_msgid: t.id,
        gm_thrid: t.id,
        imap_uid: t.id as u32,
        message_id_header: format!("<proj{}@demo.example>", t.id),
        from_addr: from_addr.into(),
        from_name: from_name.into(),
        to_addrs: to,
        subject: t.subject.into(),
        body_text: "A line of project mail for the Projects demo.".into(),
        received_at: now_unix() - t.ago,
        is_read: !t.unread,
        labels,
        ..Default::default()
    };
    upsert_message(c, &m, t.c)?;
    Ok(())
}

pub fn seed(db: &Db) -> anyhow::Result<()> {
    db.with_conn(|c| {
        let now = now_unix();
        for p in ["Acme relaunch", "Tax 2026", "Studio move"] {
            projects::create(c, p, now).expect("create demo project");
        }
        // Made in Gmail only: no create job, nested one is read-only.
        wf::add_gmail_label(c, "Projects/Made in Gmail")?;
        wf::add_gmail_label(c, "Projects/Studio/Web")?;
        let (ann, bo, cy) = (
            ("Ann Example", "ann@acme.example"),
            ("Bo Example", "bo@tax.example"),
            ("Cy Example", "cy@studio.example"),
        );
        let acme: &[&str] = &["Acme relaunch"];
        let tax: &[&str] = &["Tax 2026"];
        let studio: &[&str] = &["Studio move"];
        let nested: &[&str] = &["Studio/Web"];
        let day = 86_400;
        let rows = [
            T { id: 9500, c: Container::Screener, who: ("Dee Example", "dee@acme.example"), subject: "Hello from the Acme agency", project: acme, ago: 3_600, extra: &[], unread: true },
            T { id: 9501, c: Container::NeedsAnswer, who: ann, subject: "Relaunch: copy for the landing page", project: acme, ago: 2 * 3_600, extra: &[], unread: true },
            T { id: 9502, c: Container::Waiting, who: ann, subject: "Relaunch: budget sign-off", project: acme, ago: day, extra: &[], unread: false },
            T { id: 9503, c: Container::Feed, who: ("Acme News", "news@acme.example"), subject: "Acme product update", project: acme, ago: 2 * day, extra: &[], unread: false },
            T { id: 9504, c: Container::PaperTrail, who: ("Acme Billing", "billing@acme.example"), subject: "Invoice 2026-114", project: acme, ago: 3 * day, extra: &[], unread: false },
            T { id: 9505, c: Container::Done, who: ann, subject: "Relaunch kickoff notes", project: acme, ago: 9 * day, extra: &[], unread: false },
            T { id: 9506, c: Container::Done, who: ann, subject: "Relaunch: check the redirects", project: acme, ago: 4 * day, extra: &["To do"], unread: false },
            T { id: 9507, c: Container::Done, who: ann, subject: "Relaunch: press list", project: acme, ago: 5 * day, extra: &[], unread: false },
            T { id: 9508, c: Container::Done, who: ann, subject: "Re: Relaunch kickoff", project: acme, ago: 8 * day, extra: &["\\Sent"], unread: false },
            T { id: 9510, c: Container::NeedsAnswer, who: bo, subject: "Tax 2026: missing receipts", project: tax, ago: 5 * 3_600, extra: &[], unread: true },
            T { id: 9511, c: Container::PaperTrail, who: ("Tax Office", "office@tax.example"), subject: "Notice of assessment", project: tax, ago: 6 * day, extra: &[], unread: false },
            T { id: 9512, c: Container::Done, who: bo, subject: "Tax 2026: advisor call", project: tax, ago: 12 * day, extra: &[], unread: false },
            T { id: 9513, c: Container::Done, who: ("Tax Office", "office@tax.example"), subject: "Tax 2026: receipts folder", project: tax, ago: 7 * day, extra: &["\\Sent"], unread: false },
            T { id: 9520, c: Container::Waiting, who: cy, subject: "Studio move: lease terms", project: studio, ago: 2 * day, extra: &[], unread: false },
            T { id: 9521, c: Container::NeedsAnswer, who: cy, subject: "Studio move: keys on Friday", project: studio, ago: 4 * 3_600, extra: &[], unread: true },
            T { id: 9522, c: Container::Done, who: cy, subject: "Studio move: packing list", project: studio, ago: 3 * day, extra: &[], unread: false },
            T { id: 9523, c: Container::Feed, who: ("Movers", "hello@movers.example"), subject: "Your moving quote", project: studio, ago: 10 * day, extra: &[], unread: false },
            T { id: 9530, c: Container::Done, who: cy, subject: "Studio website: launch checklist", project: nested, ago: day, extra: &[], unread: false },
            // Two projects at once.
            T { id: 9531, c: Container::NeedsAnswer, who: bo, subject: "Studio move: tax effect of the deposit", project: &["Studio move", "Tax 2026"], ago: 6 * 3_600, extra: &[], unread: false },
        ];
        for t in &rows {
            mail(c, t)?;
        }
        // My replies inside Acme / Studio threads, for the sent timeline (messages 9541-9546).
        let replies: [(i64, i64, &str, i64); 6] = [
            (9541, 9502, "Ann Example <ann@acme.example>", day - 3_600),
            (9542, 9505, "Ann Example <ann@acme.example>", 9 * day - 7_200),
            (9543, 9506, "ann@acme.example", 4 * day - 3_600),
            (9544, 9501, "Ann Example <ann@acme.example>", 3 * day),
            (9545, 9504, "billing@acme.example", 3 * day - 600),
            (9546, 9520, "Cy Example <cy@studio.example>", 2 * day - 1_800),
        ];
        for (id, thrid, to, ago) in replies {
            let labels: Vec<String> = rows
                .iter()
                .find(|t| t.id == thrid)
                .map(|t| t.project.iter().map(|p| projects::label_of(p)).collect())
                .unwrap_or_default();
            let subject = rows.iter().find(|t| t.id == thrid).map_or("", |t| t.subject);
            let m = NewMessage {
                gm_msgid: id,
                gm_thrid: thrid,
                imap_uid: id as u32,
                message_id_header: format!("<proj{id}@demo.example>"),
                from_addr: ME.into(),
                from_name: "Me".into(),
                to_addrs: vec![to.to_string(), if id == 9541 { "Bo Example <bo@tax.example>".into() } else { String::new() }]
                    .into_iter()
                    .filter(|a| !a.is_empty())
                    .collect(),
                subject: format!("Re: {subject}"),
                body_text: "My answer in the project.".into(),
                received_at: now - ago,
                is_read: true,
                labels: labels.into_iter().chain(["\\Sent".to_string()]).collect(),
                ..Default::default()
            };
            let cont = rows.iter().find(|t| t.id == thrid).map_or(Container::Done, |t| t.c);
            upsert_message(c, &m, cont)?;
        }
        // Older Acme history for the activity axis (messages 9550-9599): bursts 5, 4, 3 and 1
        // months ago, mixed sent / received, spread over five threads.
        let bursts: [(i64, i64, usize); 5] = [(150, 2, 9), (122, 1, 3), (95, 6, 14), (61, 2, 5), (31, 3, 9)];
        let acme_threads = [9505_i64, 9502, 9507, 9504, 9506];
        let mut id = 9550_i64;
        for (k, (days, span, n)) in bursts.iter().enumerate() {
            for j in 0..*n {
                let thrid = acme_threads[(k + j) % acme_threads.len()];
                let sent = (j * 7 + k) % 3 == 0;
                let ago = days * day - (j as i64) * span * day / (*n as i64) - (j as i64 * 2_917) % 7_200;
                let subject = rows.iter().find(|t| t.id == thrid).map_or("", |t| t.subject);
                let (from_name, from_addr, to) = if sent {
                    ("Me", ME, "Ann Example <ann@acme.example>")
                } else {
                    ("Ann Example", "ann@acme.example", ME)
                };
                let m = NewMessage {
                    gm_msgid: id,
                    gm_thrid: thrid,
                    imap_uid: id as u32,
                    message_id_header: format!("<proj{id}@demo.example>"),
                    from_addr: from_addr.into(),
                    from_name: from_name.into(),
                    to_addrs: vec![to.to_string()],
                    subject: format!("Re: {subject}"),
                    body_text: "Earlier project mail.".into(),
                    received_at: now - ago,
                    is_read: true,
                    labels: vec![projects::label_of("Acme relaunch")]
                        .into_iter()
                        .chain(sent.then(|| "\\Sent".to_string()))
                        .collect(),
                    ..Default::default()
                };
                let cont = rows.iter().find(|t| t.id == thrid).map_or(Container::Done, |t| t.c);
                upsert_message(c, &m, cont)?;
                id += 1;
            }
        }
        // Files of the Files tab: (message, names); 9541 and 9545 are mine.
        type Files = [(&'static str, &'static str, usize)];
        let files: [(i64, &Files); 6] = [
            (9501, &[("Landing page copy.docx", "application/vnd.openxmlformats-officedocument.wordprocessingml.document", 48_200)]),
            (9504, &[("Invoice 2026-114.pdf", "application/pdf", 182_000)]),
            (9505, &[("Kickoff notes.pdf", "application/pdf", 96_500), ("Timeline.xlsx", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", 21_300)]),
            (9541, &[("Budget v2.xlsx", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", 33_900)]),
            (9545, &[("Purchase order.pdf", "application/pdf", 64_000)]),
            (9551, &[("Moodboard.png", "image/png", 2_400_000)]),
        ];
        for (msgid, list) in files {
            let list: Vec<AttachmentMeta> = list
                .iter()
                .map(|(name, ct, size)| AttachmentMeta {
                    filename: name.to_string(),
                    content_type: ct.to_string(),
                    size: *size,
                    ..Default::default()
                })
                .collect();
            attachments::set(c, msgid, &list)?;
            c.execute("UPDATE messages SET has_attachments = 1 WHERE gm_msgid = ?1", [msgid])?;
        }
        // Snoozed (thread 9507 of Acme wakes tomorrow).
        c.execute(
            "UPDATE threads SET snoozed_until = ?1, snooze_prev = 'needs-answer' WHERE gm_thrid = 9507",
            [now + day],
        )?;
        Ok(())
    })?;
    Ok(())
}
