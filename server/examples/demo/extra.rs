//! Extra demo data so that every screen has something to show (design review).
//!
//! Uses the library's own DB functions (thread state, outbox, snippets, signatures, trash,
//! ics, push notes). Fake people use `*.example` / `example.org` domains; only service
//! senders that features key on (`notifications@github.com`, `support@npmjs.com`) are real.
//!
//! Intentionally empty: the Gmail label `Newsletters` (sidebar entry, `/view/label?name=Newsletters`
//! shows the empty state). The agenda strip (`/agenda`) is fed by `demo_ics` served on
//! `127.0.0.1:8098` (run with `GOOGLE_CALENDAR_ICAL_URL=http://127.0.0.1:8098/cal.ics`). Not seedable: trashed threads are hidden everywhere by design (only the
//! undo toast reaches them).

use email_server::config::Config;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::workflow as wf;
use email_server::db::{Container, Db, DbResult, now_unix};
use email_server::workflow::Headers;
use rusqlite::Connection;

const HOUR: i64 = 3600;
const DAY: i64 = 86_400;

/// Senders whose mail carries `List-Unsubscribe` (sender categories demo).
const NEWSLETTERS: [&str; 3] = [
    "hello@substack.com",
    "digest@medium.com",
    "news@morningbrew.example",
];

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
    // Newsletter platforms: bulk mail (drives the "news" suggestion).
    if NEWSLETTERS.contains(&m.from.1) {
        headers.insert(
            "list-unsubscribe".into(),
            format!(
                "<mailto:unsub@{}>",
                m.from.1.rsplit('@').next().unwrap_or("x.example")
            ),
        );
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
        labels: if m.from.1 == "me@example.com" {
            vec!["\\Sent".into()]
        } else {
            Vec::new()
        },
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
<img src=\"https://cdn.example.org/banner.png\" width=\"600\" alt=\"banner\"><img src=\"https://u1.list-manage.com/track/open.php?u=1\" width=\"1\" height=\"1\">\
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

/// Newsletter built like a streaming-service mail: full-height wrappers, a 640px table, floats.
fn modern_newsletter_html() -> String {
    let mut h = String::from(
        "<div style=\"height:100%;min-height:100%;background-color:#000000\">\
<table width=\"100%\" height=\"100%\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\" style=\"height:100%;background-color:#000000\"><tr><td align=\"center\" valign=\"top\" style=\"height:100%\">\
<table width=\"640\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\" style=\"width:640px;min-width:640px;background-color:#141414;color:#ffffff\">\
<tr><td style=\"padding:24px 40px\"><img src=\"https://img.streamly.example/logo.png\" width=\"120\" height=\"32\" alt=\"Streamly\"></td></tr>\
<tr><td><img src=\"https://img.streamly.example/hero.jpg\" width=\"640\" alt=\"hero\" style=\"display:block;width:640px\"></td></tr>",
    );
    for i in 1..=5 {
        h.push_str(&format!(
            "<tr><td style=\"padding:20px 40px\"><table align=\"left\" width=\"260\" style=\"width:260px\"><tr><td>\
<img src=\"https://img.streamly.example/show{i}.jpg\" width=\"260\" alt=\"Show {i}\"></td></tr></table>\
<h2 style=\"font-size:22px;color:#ffffff\">Show {i}</h2><p style=\"color:#b3b3b3\">A new season starts this week. \
Watch every episode from Friday on any device.</p></td></tr>"
        ));
    }
    h.push_str(
        "<tr><td style=\"padding:24px 40px;color:#808080;font-size:12px\">Questions? Call 0800 000 000.<br>\
<a href=\"https://streamly.example/unsub\" style=\"color:#808080\">Unsubscribe</a></td></tr>\
</table></td></tr></table></div>\
<img src=\"https://t.streamly.example/open.gif\" width=\"1\" height=\"1\">",
    );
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

        // To do: parked follow-ups (one with a fresh unread reply).
        simple(conn, 360, NeedsAnswer, me("Lena Brandt", "lena@brandt.example"), "Tax documents 2026", "Please collect the receipts before March.", 60 * 26, false)?;
        simple(conn, 361, Waiting, me("Omar Aziz", "omar@aziz.example"), "Re: Flat viewing", "Saturday works, bring the contract.", 60 * 40, false)?;
        simple(conn, 362, Feed, me("Sofia Marin", "sofia@marin.example"), "Book recommendations", "The three I mentioned over lunch.", 60 * 60, false)?;
        simple(conn, 363, NeedsAnswer, me("Piet de Vries", "piet@devries.example"), "Re: Bike repair quote", "New quote attached, can you confirm?", 20, true)?;
        for id in [360, 361, 362, 363] {
            email_server::db::thread_state::set_todo(conn, id, true, None)?;
        }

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
            thrid: 339, // 340 is the comdirect bank thread
            c: Feed,
            from: ("The Example Review", "editor@review.example.org"),
            subject: "The Example Review: December issue",
            body: "The Example Review, December. Designing for density, keyboard-first apps, typography, calm notifications.",
            html: Some(newsletter_html()),
            ago_min: 75,
            read: false,
            ics: false,
        })?;

        // Modern newsletter shape (frame-scroll fix): 100% / 100vh heights, fixed-width centered
        // table, a floated block, late remote images. The frame must grow to fit it.
        put(conn, Msg {
            thrid: 6200,
            c: Feed,
            from: ("Streamly", "info@mailer.streamly.example"),
            subject: "New this week on Streamly",
            body: "New this week on Streamly: five shows and a film night.",
            html: Some(modern_newsletter_html()),
            ago_min: 80,
            read: false,
            ics: false,
        })?;

        // Mail I sent (v14-c): rows and message headers show "You".
        for (thrid, c, to, subject, body, ago_min) in [
            (350, Waiting, "priya@clients.example", "Draft agreement attached", "Hi Priya, here is the draft agreement. Tell me what to change.", 200),
            (351, Waiting, "lena@hart.example", "Dinner on Friday?", "Lena, are you free Friday evening? I booked nothing yet.", 400),
            (352, Done, "sam.notes@example.net", "Notes to self: Q1 plan", "Q1: ship notifications, trim the sidebar, review the rules page.", 900),
        ] {
            put(conn, Msg {
                thrid,
                c,
                from: ("Sam Example", "me@example.com"),
                subject,
                body,
                html: None,
                ago_min,
                read: true,
                ics: false,
            })?;
            // `put` addresses every message to me: the Sent view shows the real recipient.
            conn.execute(
                "UPDATE messages SET to_addrs = json_array(?1) WHERE gm_thrid = ?2",
                rusqlite::params![to, thrid],
            )?;
        }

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

        // Sender categories (v14-b): service senders the heuristics know, plus a few manual choices.
        let cats: [(&str, &str, &str, Container, &str, &str, i64); 22] = [
            ("CSOB", "statements@csob.cz", "Your account statement for November", Container::PaperTrail, "Statement attached.", "finance", 60 * 30),
            ("PayPal", "alerts@paypal.com", "You sent a payment of 25.00 EUR", Container::PaperTrail, "Payment completed.", "finance", 60 * 50),
            ("Alza", "orders@alza.cz", "Your order 7731 has shipped", Container::PaperTrail, "Track your parcel.", "shopping", 60 * 12),
            ("Amazon", "shipment-tracking@amazon.com", "Delivered: your package", Container::PaperTrail, "Left at the door.", "shopping", 60 * 40),
            ("Booking.com", "noreply@booking.com", "Your stay in Lisbon is confirmed", Container::PaperTrail, "Check-in from 15:00.", "travel", 60 * 26),
            ("Ryanair", "no-reply@ryanair.com", "Boarding pass PRG-STN", Container::PaperTrail, "Gate opens 40 min before.", "travel", 60 * 60),
            ("Bolt", "receipts@bolt.eu", "Your ride receipt", Container::Feed, "Trip total 8.40 EUR.", "travel", 60 * 90),
            ("GitHub", "noreply@github.com", "Run failed: CI / build", Container::Feed, "Workflow failed on main.", "dev", 60 * 5),
            ("Vercel", "notifications@vercel.com", "Deployment ready", Container::Feed, "Preview is live.", "dev", 60 * 7),
            ("LinkedIn", "notifications@linkedin.com", "You appeared in 9 searches", Container::Feed, "See who viewed you.", "social", 60 * 22),
            ("Reddit", "noreply@reddit.com", "Top posts in r/rust", Container::Feed, "This week's best.", "social", 60 * 33),
            ("Substack", "hello@substack.com", "The slow web, part 3", Container::Feed, "A long read for Sunday.", "news", 60 * 14),
            ("Medium Daily Digest", "digest@medium.com", "Stories for you", Container::Feed, "Picked by topic.", "news", 60 * 18),
            ("Morning Brew", "news@morningbrew.example", "Markets, minus the noise", Container::Feed, "Five minutes.", "news", 60 * 20),
            ("Dr. Novak Clinic", "reception@novak-clinic.example", "Your appointment on Tuesday", Container::PaperTrail, "Please arrive 10 min early.", "health", 60 * 70),
            ("Lekarna Plus", "pharmacy@lekarna-plus.example", "Your prescription is ready", Container::PaperTrail, "Pick up before Friday.", "health", 60 * 100),
            ("Finance Office", "info@financnisprava.gov.cz", "Tax return received", Container::PaperTrail, "Reference 2026/448.", "civic", 60 * 24 * 2),
            ("CEZ Energy", "billing@cez.cz", "Your electricity bill", Container::PaperTrail, "Due in 14 days.", "civic", 60 * 24 * 3),
            ("Aunt Marta", "marta.kral@gmail.com", "Sunday lunch?", Container::NeedsAnswer, "Are you free this weekend?", "personal", 60 * 3),
            ("Jakub Dvorak", "jakub.dvorak@seznam.cz", "Photos from the hike", Container::NeedsAnswer, "Here they are.", "personal", 60 * 6),
            ("Unknown Co", "contact@zxqv-widgets.example", "Quick question about widgets", Container::Feed, "Hello, are you the right person?", "none", 60 * 9),
            ("Mystery Sender", "team@mystery-labs.example", "You have been selected", Container::Feed, "Claim your reward.", "none", 60 * 11),
        ];
        for (i, (name, addr, subject, c, text, _expect, ago)) in cats.into_iter().enumerate() {
            simple(conn, 400 + i as i64, c, (name, addr), subject, text, ago, i % 3 == 0)?;
        }
        // Manual choices (table `sender_categories`): one address, one `@domain`, one `other`.
        for (pattern, category) in [
            ("hello@substack.com", "news"),
            ("@booking.com", "travel"),
            ("contact@zxqv-widgets.example", "other"),
        ] {
            conn.execute(
                "INSERT OR REPLACE INTO sender_categories(pattern, category, set_at) VALUES (?1, ?2, ?3)",
                rusqlite::params![pattern, category, now],
            )?;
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
        // v20 WP-D: a 12-message thread (10 fold, last open, one unread near the end stays open) and 250 old threads in Done (paging).
        for i in 0..12i64 {
            let (name, addr) = if i % 2 == 0 { ("Dana Example", "dana@acme.example") } else { ("Sam Example", "me@example.com") };
            let body = format!("Message {} of the launch-plan thread. We agreed on the rollout order, the owner of each step and the date for the next check-in. Details follow in the notes below.", i + 1);
            let msg = NewMessage {
                gm_msgid: 6100 + i,
                gm_thrid: 6000,
                imap_uid: (6100 + i) as u32,
                message_id_header: format!("<launch{i}@demo.example>"),
                from_addr: addr.into(),
                from_name: name.into(),
                to_addrs: vec![if addr == "me@example.com" { "Dana Example <dana@acme.example>" } else { "Sam Example <me@example.com>" }.into()],
                subject: "Launch plan: rollout order".into(),
                body_html_clean: Some(email_server::imap::parse::sanitize_html(&format!("<p>{body}</p><p>Thanks,<br>{name}</p>"))),
                body_text: body,
                labels: if addr == "me@example.com" { vec!["\\Sent".into()] } else { Vec::new() },
                is_read: i != 10,
                received_at: now_unix() - (3000 - i * 120) * 60,
                ..Default::default()
            };
            upsert_message(conn, &msg, NeedsAnswer)?;
        }
        for i in 0..250i64 {
            let addr: &'static str = Box::leak(format!("bot{i}@archive{i}.example").into_boxed_str());
            simple(conn, 7000 + i, Done, ("Archive Bot", addr), &format!("Archived notice #{}", 250 - i), "Old mail kept for the paging demo.", 60_000 + i * 90, true)?;
        }
        Ok(())
    })?;
    db.with_conn(|conn| {
        wf::recompute_groups(conn, cfg)?;
        // recompute may re-flag; keep the muted / snoozed threads where state put them.
        Ok(())
    })?;
    Ok(())
}

/// A Google-style iCal feed with events relative to now (UTC times, a weekly recurring event,
/// an all-day event, one cancelled). Served by the demo for the agenda strip in mock mode.
pub fn demo_ics() -> String {
    let now = now_unix();
    let day0 = now - now.rem_euclid(DAY);
    let at = |d: i64, h: i64| email_server::ics::ics_utc(day0 + d * DAY + h * HOUR);
    let date = |d: i64| at(d, 0)[..8].to_string();
    let ev = |uid: &str, extra: &str| {
        format!("BEGIN:VEVENT\r\nUID:{uid}@calendar.example\r\n{extra}END:VEVENT\r\n")
    };
    let mut s = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//demo//EN\r\n");
    s += &ev(
        "a",
        &format!(
            "SUMMARY:Design review\r\nLOCATION:Room 4\r\nDTSTART:{}\r\nDTEND:{}\r\n",
            at(0, 15),
            at(0, 16)
        ),
    );
    s += &ev(
        "b",
        &format!(
            "SUMMARY:Dentist\r\nDTSTART:{}\r\nDTEND:{}\r\n",
            at(1, 8),
            at(1, 9)
        ),
    );
    s += &ev(
        "c",
        &format!(
            "SUMMARY:Team offsite\r\nDTSTART;VALUE=DATE:{}\r\nDTEND;VALUE=DATE:{}\r\n",
            date(3),
            date(4)
        ),
    );
    s += &ev(
        "d",
        &format!(
            "SUMMARY:Weekly sync\r\nDTSTART:{}\r\nDTEND:{}\r\nRRULE:FREQ=WEEKLY\r\n",
            at(-14, 9),
            at(-14, 10)
        ),
    );
    s += &ev(
        "e",
        &format!(
            "SUMMARY:Cancelled call\r\nSTATUS:CANCELLED\r\nDTSTART:{}\r\n",
            at(2, 12)
        ),
    );
    // Long titles and a crowded day, to check the sidebar layout and scrolling.
    let long = [
        (
            1,
            8,
            "Erna: Val an baumtagung mit dem gesamten Teilnehmerkreis",
            "02-C-02",
        ),
        (
            1,
            10,
            "Quarterly planning with finance, legal and the platform team",
            "Conference room Heidelberg, 3rd floor",
        ),
        (2, 9, "Kinderarzt", ""),
        (
            2,
            14,
            "Workshop: migrating the mail pipeline to the new queue",
            "Room 12",
        ),
        (
            4,
            11,
            "Lunch with Johann-Sebastian Bachmann-Schulze",
            "Cafe",
        ),
        (5, 16, "Retro", ""),
        (6, 9, "Board prep and investor update call", "Zoom"),
    ];
    for (i, (d, h, t, loc)) in long.iter().enumerate() {
        s += &ev(
            &format!("l{i}"),
            &format!(
                "SUMMARY:{t}\r\nLOCATION:{loc}\r\nDTSTART:{}\r\nDTEND:{}\r\n",
                at(*d, *h),
                at(*d, *h + 1)
            ),
        );
    }
    s + "END:VCALENDAR\r\n"
}
