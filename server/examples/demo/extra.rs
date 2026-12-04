//! Extra demo data so that every screen has something to show (design review).
//!
//! Uses the library's own DB functions (thread state, outbox, snippets, signatures, trash,
//! ics, push notes). Fake people use `*.example` / `example.org` domains; only service
//! senders that features key on (`notifications@github.com`, `support@npmjs.com`) are real.
//!
//! Intentionally empty: the Gmail label `Newsletters` (sidebar entry, `/view/label?name=Newsletters`
//! shows the empty state). Not seedable: the agenda strip (`/agenda`, needs Google Calendar
//! credentials and network) and trashed threads are hidden everywhere by design (only the
//! undo toast reaches them).

use email_server::config::Config;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::workflow as wf;
use email_server::db::{Container, Db, DbResult, now_unix};
use email_server::workflow::Headers;
use rusqlite::Connection;

const HOUR: i64 = 3600;
const DAY: i64 = 86_400;

/// One message of a thread (`ago_min` minutes old).
struct Msg<'a> {
    thrid: i64,
    c: Container,
    from: (&'a str, &'a str),
    subject: &'a str,
    body: &'a str,
    html: Option<String>,
    ago_min: i64,
    read: bool,
    ics: bool,
}

fn put(conn: &mut Connection, m: Msg<'_>) -> DbResult<()> {
    let id = 5000 + m.thrid;
    let mut headers = Headers::new();
    if m.c == Container::Feed {
        headers.insert("list-id".into(), "<news.example.org>".into());
    }
    let msg = NewMessage {
        gm_msgid: id,
        gm_thrid: m.thrid,
        imap_uid: id as u32,
        message_id_header: format!("<x{id}@demo.example>"),
        from_addr: m.from.1.into(),
        from_name: m.from.0.into(),
        to_addrs: vec!["Sam Example <me@example.com>".into()],
        subject: m.subject.into(),
        body_text: m.body.into(),
        body_html_clean: m.html.map(|h| email_server::imap::parse::sanitize_html(&h)),
        is_read: m.read,
        has_ics: m.ics,
        received_at: now_unix() - m.ago_min * 60,
        headers,
        ..Default::default()
    };
    upsert_message(conn, &msg, m.c)?;
    Ok(())
}

#[allow(clippy::too_many_arguments)] // compact sample table
fn simple(
    conn: &mut Connection,
    thrid: i64,
    c: Container,
    from: (&str, &str),
    subject: &str,
    body: &str,
    ago_min: i64,
    read: bool,
) -> DbResult<()> {
    put(
        conn,
        Msg {
            thrid,
            c,
            from,
            subject,
            body,
            html: None,
            ago_min,
            read,
            ics: false,
        },
    )
}

fn invite(start: i64, uid: &str, summary: &str, place: &str, who: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nPRODID:-//Example//Calendar//EN\r\nVERSION:2.0\r\nMETHOD:REQUEST\r\n\
BEGIN:VEVENT\r\nDTSTART:{}\r\nDTEND:{}\r\nDTSTAMP:{}\r\nORGANIZER;CN={who}:mailto:organizer@calendar.example\r\n\
UID:{uid}@calendar.example\r\nATTENDEE;PARTSTAT=NEEDS-ACTION;RSVP=TRUE;CN=Sam Example:mailto:me@example.com\r\n\
SEQUENCE:0\r\nSUMMARY:{summary}\r\nLOCATION:{place}\r\nDESCRIPTION:Agenda is in the shared doc.\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        email_server::ics::ics_utc(start),
        email_server::ics::ics_utc(start + HOUR),
        email_server::ics::ics_utc(now_unix()),
    )
}

fn newsletter_html() -> String {
    let mut h = String::from(
        "<h1>The Example Review: December</h1>\
<img src=\"https://cdn.example.org/banner.png\" width=\"600\" alt=\"banner\">\
<p>Welcome to this month's long read. Remote images are blocked until you load them.</p>",
    );
    for (i, t) in [
        "Designing for density",
        "Keyboard-first apps",
        "Notes on typography",
        "Calm notifications",
    ]
    .iter()
    .enumerate()
    {
        h.push_str(&format!(
            "<h2>{}. {t}</h2><img src=\"https://cdn.example.org/s{i}.jpg\" width=\"560\" alt=\"{t}\">",
            i + 1
        ));
        for _ in 0..3 {
            h.push_str("<p>Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud exercitation ullamco laboris nisi ut aliquip ex ea commodo consequat.</p>");
        }
        h.push_str("<table border=\"1\" cellpadding=\"6\"><tr><th>Metric</th><th>Before</th><th>After</th></tr>\
<tr><td>Rows per screen</td><td>12</td><td>18</td></tr><tr><td>Time to triage</td><td>9 min</td><td>4 min</td></tr></table>");
    }
    h.push_str("<h3>Links</h3><ul><li><a href=\"https://example.org/a\">Article A</a></li><li><a href=\"https://example.org/b\">Article B</a></li></ul><hr><p><small>You get this because you subscribed. <a href=\"https://example.org/unsub\">Unsubscribe</a></small></p>");
    h
}

/// Seed everything; call after `seed` and `seed_workflow`.
pub fn seed(db: &Db, cfg: &Config) -> anyhow::Result<()> {
    let now = now_unix();
    db.with_conn(|conn| {
        use Container::*;
        let me = |n: &'static str, a: &'static str| (n, a);

        // Waiting (3 with the existing 2), Paper trail, Done, Trash.
        simple(conn, 300, Waiting, me("Priya Raman", "priya@clients.example"), "Re: Proposal v2", "Thanks, I will get back to you after the board meeting.", 60 * 30, true)?;
        simple(conn, 301, Waiting, me("Tomas Berg", "tomas@vendor.example"), "Re: Quote for 40 seats", "We are checking the volume discount with finance.", 60 * 52, true)?;
        simple(conn, 302, PaperTrail, me("Shop", "billing@shop.example"), "Receipt for order 88123", "Total 48.00 EUR. Paid with card ending 4242.", 60 * 70, true)?;
        simple(conn, 303, PaperTrail, me("Rail Co", "tickets@rail.example"), "Your e-ticket: Prague to Vienna", "Seat 42, coach 7. Show the QR code at the gate.", 60 * 24 * 6, true)?;
        simple(conn, 304, Done, me("Lena Hart", "lena@hart.example"), "Re: Lunch Friday", "Great, see you at 12:30.", 60 * 24 * 9, true)?;
        simple(conn, 305, Done, me("Office", "office@work.example"), "Parking permit renewed", "Your permit is valid until next December.", 60 * 24 * 21, true)?;
        simple(conn, 306, Done, me("Old Promo", "deals@oldshop.example"), "Last chance: 20% off", "Offer ends tonight.", 60 * 24 * 3, false)?;
        simple(conn, 307, Done, me("Survey Bot", "survey@feedback.example"), "How did we do?", "Rate your support experience.", 60 * 24 * 4, false)?;
        for t in [306, 307] {
            email_server::db::trash::trash(conn, t)?;
        }

        // Stacks: npm scope (3 packages) and an auto-template stack (3 numbered builds).
        for (i, p) in ["button", "icons", "tokens"].iter().enumerate() {
            let subject = format!("[npm] Published @example-ui/{p}@2.1.{i}");
            simple(conn, 310 + i as i64, Feed, me("npm", "support@npmjs.com"), &subject, "Your package was published.", 90 + 20 * i as i64, false)?;
        }
        for (i, n) in [1041, 1042, 1043].iter().enumerate() {
            let subject = format!("Build #{n} passed for web/app");
            simple(conn, 313 + i as i64, Feed, me("Builds", "noreply@builds.example.org"), &subject, "All 212 checks passed.", 40 + 15 * i as i64, false)?;
        }
        // Two more Dev-view threads (sender listed in `[dev] extra_senders`).
        simple(conn, 316, NeedsAnswer, me("Deploys", "alerts@builds.example.org"), "Deploy to staging failed", "Step migrate exited with code 1.", 12, false)?;
        simple(conn, 317, Feed, me("Deploys", "alerts@builds.example.org"), "Deploy to production finished", "Version 1.9.0 is live.", 150, true)?;

        // Thread state: snoozed, set aside, muted, reminders.
        simple(conn, 320, NeedsAnswer, me("Ines Duarte", "ines@partners.example"), "Contract redlines", "Can you look at the redlines before Monday?", 60 * 5, true)?;
        simple(conn, 321, NeedsAnswer, me("Karl Olsen", "karl@olsen.example"), "Conference talk idea", "Would you like to co-present in spring?", 60 * 8, true)?;
        simple(conn, 322, NeedsAnswer, me("Mira Sol", "mira@studio.example"), "Brand guidelines v3", "Final PDF is in the shared folder.", 60 * 14, true)?;
        simple(conn, 323, NeedsAnswer, me("Dev Patel", "dev@team.example"), "Onboarding checklist", "Keep this handy for the new hire.", 60 * 30, true)?;
        simple(conn, 324, NeedsAnswer, me("All Hands", "allhands@work.example"), "Re: Re: Re: Offsite polls", "Vote for the venue, again.", 60 * 20, false)?;
        simple(conn, 325, Waiting, me("Yusuf Kaya", "yusuf@kaya.example"), "Re: Invoice question", "I will check with accounting.", 60 * 48, true)?;
        simple(conn, 326, Waiting, me("Greta Lund", "greta@lund.example"), "Re: Photos from the trip", "Sending the album tomorrow.", 60 * 24 * 3, true)?;
        email_server::db::thread_state::snooze(conn, 320, now + 3 * HOUR)?;
        email_server::db::thread_state::snooze(conn, 321, now + 2 * DAY)?;
        email_server::db::thread_state::set_pinned(conn, 322, true)?;
        email_server::db::thread_state::set_pinned(conn, 323, true)?;
        email_server::db::thread_state::set_muted(conn, 324, true)?;
        email_server::db::thread_state::set_reminder(conn, 325, now + DAY, now)?;
        email_server::db::thread_state::set_reminder(conn, 326, now + 4 * DAY, now)?;

        // Invites: tomorrow-ish and next week (shown with the RSVP buttons).
        let tomorrow = (now / HOUR + 26) * HOUR;
        for (id, start, summary, place, who) in [
            (330, tomorrow, "Design review", "Room 4 / video", "Alex Rivera"),
            (331, tomorrow + 6 * DAY, "Quarterly planning", "Main office", "Jo Marsh"),
        ] {
            put(conn, Msg {
                thrid: id,
                c: NeedsAnswer,
                from: (who, "organizer@calendar.example"),
                subject: &format!("Invitation: {summary}"),
                body: &format!("{who} invited you to {summary} ({place})."),
                html: None,
                ago_min: 60 * 3,
                read: false,
                ics: true,
            })?;
            email_server::ics::store(conn, 5000 + id, &invite(start, &format!("evt{id}"), summary, place, who))?;
        }

        // Long newsletter with blocked remote images.
        put(conn, Msg {
            thrid: 340,
            c: Feed,
            from: ("The Example Review", "editor@review.example.org"),
            subject: "The Example Review: December issue",
            body: "The Example Review, December. Designing for density, keyboard-first apps, typography, calm notifications.",
            html: Some(newsletter_html()),
            ago_min: 75,
            read: false,
            ics: false,
        })?;

        // Scheduled sends.
        for (to, subject, text, days) in [
            ("priya@clients.example", "Follow-up on the proposal", "Hi Priya, a short follow-up after the board meeting.", 2),
            ("lena@hart.example", "Happy birthday!", "Many happy returns, Lena.", 9),
        ] {
            let mail = email_server::sender::OutgoingEmail {
                from: "me@example.com".into(),
                from_name: "Sam Example".into(),
                to: vec![to.into()],
                subject: subject.into(),
                text: text.into(),
                message_id: format!("<sched-{days}@demo.example>"),
                ..Default::default()
            };
            email_server::db::outbox::enqueue(conn, "me@example.com", &serde_json::to_string(&mail)?, now + days * DAY)?;
        }

        // Snippets.
        for (n, b) in [
            ("thanks", "Hi {first},\n\nThanks for your message. I will reply properly by {date}.\n\nSam"),
            ("meet", "Hi {first}, happy to meet. Does next week work? ({date})"),
            ("ooo", "Hi {first},\n\nI am away until {date} and will answer then."),
        ] {
            email_server::db::snippets::upsert(conn, n, b, now)?;
        }

        // Signatures: both identities (config seeds one each); save them so edits show.
        email_server::db::signatures::upsert(conn, "me@example.com", "**Sam Example**\nDesign lead, [Example Co](https://example.com)", true, true, now)?;
        email_server::db::signatures::upsert(conn, "sam@work.example", "Sam · Example Co\nsam@work.example", true, false, now)?;

        // Notification pending (kept 10 minutes by the API).
        email_server::db::push::add_note(conn, now, Some(1), "Nora Lindqvist", "Intro: design help for your launch?")?;

        // Labels (one empty on purpose) and stacks / dev flags for the new rows.
        let names: Vec<String> = ["Work", "Finance", "Travel", "OSS", "agent/todo", "agent/fyi", "Newsletters"]
            .map(String::from)
            .into();
        wf::replace_gmail_labels(conn, &names)?;
        // Banks (v14-a): real sender domains so brand tiles match; two from the same sender give the count badge.
        simple(conn, 340, NeedsAnswer, me("Postbox comdirect", "noreply@postbox.comdirect.de"), "Neues Dokument in Ihrer Postbox", "Bitte sehen Sie sich das Dokument an.", 20, false)?;
        simple(conn, 341, NeedsAnswer, me("Postbox comdirect", "noreply@postbox.comdirect.de"), "Wertpapierabrechnung", "Bitte sehen Sie sich das Dokument an.", 35, false)?;
        simple(conn, 342, NeedsAnswer, me("Trade Republic", "info@traderepublic.com"), "Ihr Sparplan wurde ausgeführt", "Bitte sehen Sie sich das Dokument an.", 50, false)?;
        simple(conn, 343, NeedsAnswer, me("Trade Republic", "info@traderepublic.com"), "Neue Steuerunterlagen", "Bitte sehen Sie sich das Dokument an.", 65, false)?;
        simple(conn, 344, NeedsAnswer, me("BW-Bank", "service@bw-bank.de"), "Ihr Kontoauszug ist da", "Bitte sehen Sie sich das Dokument an.", 80, false)?;
        simple(conn, 345, NeedsAnswer, me("ING", "service@ing.de"), "Neue Nachricht im Postfach", "Bitte sehen Sie sich das Dokument an.", 95, false)?;
        simple(conn, 346, NeedsAnswer, me("Consorsbank", "service@consorsbank.de"), "Ihre Depotübersicht", "Bitte sehen Sie sich das Dokument an.", 110, false)?;
        simple(conn, 347, NeedsAnswer, me("N26", "hello@n26.com"), "Your monthly statement", "Bitte sehen Sie sich das Dokument an.", 125, false)?;
        Ok(())
    })?;
    db.with_conn(|conn| {
        wf::recompute_groups(conn, cfg)?;
        // recompute may re-flag; keep the muted / snoozed threads where state put them.
        Ok(())
    })?;
    Ok(())
}
