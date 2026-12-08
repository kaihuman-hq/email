//! Today view data (v21 WP-B): a reminder and a snooze due today, three Waiting threads where
//! I wrote last and nobody answered for days. Threads 8001-8005, fake `*.example` people.

use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db, now_unix};

fn mail(
    c: &mut rusqlite::Connection,
    id: i64,
    container: Container,
    from: (&str, &str),
    subject: &str,
    ago: i64,
) -> email_server::db::DbResult<()> {
    let m = NewMessage {
        gm_msgid: id,
        gm_thrid: id,
        imap_uid: id as u32,
        message_id_header: format!("<today{id}@demo.example>"),
        from_addr: from.1.into(),
        from_name: from.0.into(),
        to_addrs: vec!["me@example.com".into()],
        subject: subject.into(),
        body_text: "Short note for the Today demo.".into(),
        received_at: now_unix() - ago,
        is_read: true,
        ..Default::default()
    };
    upsert_message(c, &m, container)?;
    Ok(())
}

pub fn seed(db: &Db) -> anyhow::Result<()> {
    db.with_conn(|c| {
        let now = now_unix();
        let rival = ("Priya Example", "priya@client.example");
        mail(c, 8001, Container::Done, rival, "Contract draft: your call on clause 4", 2 * 86_400)?;
        c.execute("UPDATE threads SET remind_at = ?1, remind_set_at = ?2 WHERE gm_thrid = 8001", [now + 600, now - 86_400])?;
        mail(c, 8002, Container::Done, ("Jonas Example", "jonas@studio.example"), "Photos from the offsite", 4 * 86_400)?;
        c.execute("UPDATE threads SET snoozed_until = ?1, snooze_prev = 'needs-answer' WHERE gm_thrid = 8002", [now + 2_400])?;
        for (i, (who, subj, days)) in [
            (("Mara Example", "mara@vendor.example"), "Quote for the Q1 print run", 5),
            (("Lee Example", "lee@agency.example"), "Intro call next week?", 8),
            (("Ines Example", "ines@school.example"), "Form for the trip", 12),
        ]
        .into_iter()
        .enumerate()
        {
            let id = 8003 + i as i64;
            mail(c, id, Container::Waiting, who, subj, days * 86_400)?;
            // My reply is the newest message of the thread.
            let m = NewMessage {
                gm_msgid: id + 100,
                gm_thrid: id,
                imap_uid: (id + 100) as u32,
                message_id_header: format!("<today{}@demo.example>", id + 100),
                from_addr: "me@example.com".into(),
                from_name: "Me".into(),
                to_addrs: vec![who.1.into()],
                subject: format!("Re: {subj}"),
                body_text: "Just checking in on this.".into(),
                received_at: now - days * 86_400 + 600,
                is_read: true,
                labels: vec!["\\Sent".into()],
                ..Default::default()
            };
            upsert_message(c, &m, Container::Waiting)?;
        }
        Ok(())
    })?;
    Ok(())
}
