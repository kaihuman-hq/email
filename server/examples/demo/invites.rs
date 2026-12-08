//! Calendar invites in list rows (threads 390-393, all in Needs answer): a fresh invite, an
//! update (SEQUENCE 2), a cancellation and one already accepted. The fresh invite and the
//! cancellation share their UID with events of the demo's fake Google Calendar (`roadmap`,
//! `vendor`), so the calendar path (answer / remove through Google) shows in mock mode.

use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db, now_unix};

const HOUR: i64 = 3_600;
const DAY: i64 = 86_400;

fn ics(method: &str, seq: i64, uid: &str, summary: &str, start: i64, partstat: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nPRODID:-//Example//Calendar//EN\r\nVERSION:2.0\r\nMETHOD:{method}\r\n\
BEGIN:VEVENT\r\nDTSTART:{}\r\nDTEND:{}\r\nDTSTAMP:{}\r\nORGANIZER;CN=Priya Example:mailto:priya@work.example\r\n\
UID:{uid}\r\nATTENDEE;PARTSTAT={partstat};RSVP=TRUE;CN=Sam Example:mailto:me@example.com\r\n\
SEQUENCE:{seq}\r\nSUMMARY:{summary}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        email_server::ics::ics_utc(start),
        email_server::ics::ics_utc(start + HOUR),
        email_server::ics::ics_utc(now_unix()),
    )
}

pub fn seed(db: &Db) -> anyhow::Result<()> {
    let day = now_unix().div_euclid(DAY) * DAY;
    // (thread, subject, method, seq, uid, partstat, start, hours ago)
    let rows = [
        (
            390,
            "Invitation: Roadmap workshop",
            "REQUEST",
            0,
            "roadmap@google.example",
            "NEEDS-ACTION",
            day + DAY + 12 * HOUR,
            2,
        ),
        (
            391,
            "Updated invitation: Design sync",
            "REQUEST",
            2,
            "dsync@work.example",
            "NEEDS-ACTION",
            day + 2 * DAY + 9 * HOUR,
            5,
        ),
        (
            392,
            "Canceled: Vendor demo",
            "CANCEL",
            1,
            "vendor@google.example",
            "NEEDS-ACTION",
            day + 2 * DAY + 15 * HOUR,
            8,
        ),
        (
            393,
            "Accepted: Lunch with the team",
            "REQUEST",
            0,
            "lunch@work.example",
            "ACCEPTED",
            day + 3 * DAY + 11 * HOUR,
            20,
        ),
    ];
    db.with_conn(|c| {
        for (id, subject, method, seq, uid, ps, start, ago) in rows {
            let msgid = 5000 + id;
            upsert_message(
                c,
                &NewMessage {
                    gm_msgid: msgid,
                    gm_thrid: id,
                    imap_uid: msgid as u32,
                    message_id_header: format!("<i{msgid}@demo.example>"),
                    from_addr: "priya@work.example".into(),
                    from_name: "Priya Example".into(),
                    to_addrs: vec!["Sam Example <me@example.com>".into()],
                    subject: subject.into(),
                    body_text: format!("{subject}. Open the thread to answer."),
                    has_ics: true,
                    received_at: now_unix() - ago * HOUR,
                    ..Default::default()
                },
                Container::NeedsAnswer,
            )?;
            email_server::ics::store(c, msgid, &ics(method, seq, uid, subject, start, ps))?;
        }
        Ok(())
    })?;
    Ok(())
}
