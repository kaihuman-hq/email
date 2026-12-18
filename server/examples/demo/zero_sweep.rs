//! Inbox zero / Sweep demo (zero plan, WP-S): threads 9900-9960 and `triage_log` rows.
//!
//! Needs answer holds machine notices (Stripe receipts, Bitpanda, MediaMarkt order + code, a
//! GitHub CI fail then ok of one repo stack, an old login code); Feed holds stacks (DEV digest,
//! Substack, Printful) and old unread singles (the "rest"); three stale to-dos from people; one
//! human mail in Needs answer that Sweep must never batch. `triage_log` puts two senders over
//! a suggestion bar: Stripe (8 deletes, 7 unopened; Finance needs double counts) and DEV digest (6 Done unopened);
//! the coworking desk (9941) sits one Done below the "Send to Records" bar.

use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::workflow as wf;
use email_server::db::{Container, Db, DbResult, now_unix, thread_state};
use email_server::workflow::{Group, Headers};
use rusqlite::{Connection, params};

const H: i64 = 3600;
const DAY: i64 = 86_400;

struct T {
    id: i64,
    c: Container,
    from: (&'static str, &'static str),
    subject: &'static str,
    ago_h: i64,
    read: bool,
    /// `List-ID` / `List-Unsubscribe` value (bulk mail).
    list: Option<&'static str>,
    kind: Option<&'static str>,
}

const STRIPE: (&str, &str) = ("Stripe", "noreply@stripe.com");
const BITPANDA: (&str, &str) = ("Bitpanda", "no-reply@bitpanda.com");
const MM: (&str, &str) = ("MediaMarkt", "noreply@mediamarkt.de");
const GH: (&str, &str) = ("GitHub", "notifications@github.com");
const DEV: (&str, &str) = ("DEV Community Digest", "digest@dev.example");
const SUB: (&str, &str) = ("Lenny's Newsletter", "lenny@substack.com");
const PRINT: (&str, &str) = ("Printful", "news@printful.example");

/// GitHub repo stack of the CI threads.
pub const CI_STACK: &str = "github:acme/app";

#[rustfmt::skip]
const THREADS: &[T] = &[
    // Needs answer: notices.
    T { id: 9900, c: Container::NeedsAnswer, from: STRIPE, subject: "Your receipt from Acme Hosting #1042", ago_h: 5, read: false, list: None, kind: Some("receipt") },
    T { id: 9901, c: Container::NeedsAnswer, from: STRIPE, subject: "Your receipt from Figma #2231", ago_h: 30, read: false, list: None, kind: Some("receipt") },
    T { id: 9902, c: Container::NeedsAnswer, from: STRIPE, subject: "Your receipt from Linear #881", ago_h: 70, read: true, list: None, kind: Some("receipt") },
    T { id: 9903, c: Container::NeedsAnswer, from: STRIPE, subject: "Your receipt from Vercel #5520", ago_h: 120, read: false, list: None, kind: Some("receipt") },
    T { id: 9904, c: Container::NeedsAnswer, from: STRIPE, subject: "Your receipt from Notion #7713", ago_h: 200, read: false, list: None, kind: Some("receipt") },
    T { id: 9905, c: Container::NeedsAnswer, from: BITPANDA, subject: "Deine Sparplan-Ausführung war erfolgreich", ago_h: 9, read: false, list: None, kind: Some("receipt") },
    T { id: 9906, c: Container::NeedsAnswer, from: BITPANDA, subject: "Neue Anmeldung bei Bitpanda", ago_h: 50, read: false, list: None, kind: Some("security") },
    T { id: 9907, c: Container::NeedsAnswer, from: BITPANDA, subject: "Deine Einzahlung ist eingegangen", ago_h: 96, read: true, list: None, kind: Some("receipt") },
    T { id: 9908, c: Container::NeedsAnswer, from: MM, subject: "Deine Bestellung 4471002 wurde storniert", ago_h: 20, read: false, list: None, kind: Some("order") },
    T { id: 9909, c: Container::NeedsAnswer, from: MM, subject: "Deine Bestellung wurde versandt", ago_h: 44, read: false, list: None, kind: Some("shipping") },
    T { id: 9910, c: Container::NeedsAnswer, from: MM, subject: "Dein Bestätigungscode: 318204", ago_h: 60, read: false, list: None, kind: Some("code") },
    // CI fail, then ok, of one repo (stack `github:acme/app`).
    T { id: 9911, c: Container::NeedsAnswer, from: GH, subject: "[acme/app] Run failed: CI - main (a1b2c3d)", ago_h: 6, read: false, list: Some("acme/app <app.acme.github.com>"), kind: Some("ci") },
    T { id: 9912, c: Container::NeedsAnswer, from: GH, subject: "[acme/app] Run succeeded: CI - main (d4e5f6a)", ago_h: 2, read: false, list: Some("acme/app <app.acme.github.com>"), kind: Some("ci") },
    T { id: 9913, c: Container::NeedsAnswer, from: ("Example Accounts", "no-reply@accounts.example"), subject: "Your verification code is 482913", ago_h: 52, read: true, list: None, kind: Some("code") },
    // Feed stacks.
    T { id: 9920, c: Container::Feed, from: DEV, subject: "Top 7 posts this week", ago_h: 10, read: false, list: Some("<digest.dev.example>"), kind: None },
    T { id: 9921, c: Container::Feed, from: DEV, subject: "Rust 2027 edition: what changes", ago_h: 34, read: false, list: Some("<digest.dev.example>"), kind: None },
    T { id: 9922, c: Container::Feed, from: DEV, subject: "Ten CSS tricks you missed", ago_h: 58, read: false, list: Some("<digest.dev.example>"), kind: None },
    T { id: 9923, c: Container::Feed, from: SUB, subject: "How the best PMs run 1:1s", ago_h: 15, read: false, list: Some("<lenny.substack.com>"), kind: None },
    T { id: 9924, c: Container::Feed, from: SUB, subject: "The growth playbook, part 3", ago_h: 39, read: false, list: Some("<lenny.substack.com>"), kind: None },
    T { id: 9925, c: Container::Feed, from: PRINT, subject: "New: embroidered hoodies", ago_h: 26, read: false, list: Some("<news.printful.example>"), kind: None },
    T { id: 9926, c: Container::Feed, from: PRINT, subject: "Holiday shipping deadlines", ago_h: 64, read: false, list: Some("<news.printful.example>"), kind: None },
    // Feed / Records: old unread singles (the "rest").
    T { id: 9927, c: Container::Feed, from: ("Local Bakery", "hello@bakery.example"), subject: "Christmas stollen is back", ago_h: 6 * 24, read: false, list: Some("<hello.bakery.example>"), kind: None },
    T { id: 9928, c: Container::Feed, from: ("City Library", "news@library.example"), subject: "December events", ago_h: 9 * 24, read: false, list: Some("<news.library.example>"), kind: None },
    T { id: 9929, c: Container::PaperTrail, from: ("Parking Co", "billing@parking.example"), subject: "Monthly statement November", ago_h: 11 * 24, read: false, list: None, kind: None },
    // Stale to-dos (people).
    T { id: 9930, c: Container::Done, from: ("Mia Example", "mia@friends.example"), subject: "Photos from the trip", ago_h: 20 * 24, read: true, list: None, kind: None },
    T { id: 9931, c: Container::Done, from: ("Tom Example", "tom@work.example"), subject: "Review the Q1 budget draft", ago_h: 25 * 24, read: true, list: None, kind: None },
    T { id: 9932, c: Container::Done, from: ("Ana Example", "ana@club.example"), subject: "Membership form", ago_h: 31 * 24, read: true, list: None, kind: None },
    // A person whose read mail I always mark Done (4 logged): one more Done crosses the
    // "Send … to Records?" bar (mobile e2e `steps-zero.mjs`, `data.mjs` `zero.suggest`). Read, so
    // the Done counts as opened; 3 days old, so it is below the rows other steps act on.
    T { id: 9941, c: Container::NeedsAnswer, from: ("Coworking Desk", "desk@coworking.example"), subject: "Meeting room booked: Thursday 10:00", ago_h: 72, read: true, list: None, kind: None },
    // A person in Needs answer: never batched.
    T { id: 9940, c: Container::NeedsAnswer, from: ("Jonas Example", "jonas@friends.example"), subject: "Dinner on Friday?", ago_h: 4, read: false, list: None, kind: None },
];

fn put(c: &mut Connection, t: &T, now: i64) -> DbResult<()> {
    let mut headers = Headers::new();
    if let Some(l) = t.list {
        headers.insert("list-id".into(), l.into());
        let d = t.from.1.rsplit('@').next().unwrap_or("x.example");
        headers.insert("list-unsubscribe".into(), format!("<mailto:unsub@{d}>"));
    }
    let gm = 9_900_000 + t.id;
    upsert_message(
        c,
        &NewMessage {
            gm_msgid: gm,
            gm_thrid: t.id,
            imap_uid: gm as u32,
            message_id_header: format!("<z{gm}@demo.example>"),
            from_addr: t.from.1.into(),
            from_name: t.from.0.into(),
            to_addrs: vec!["Sam Example <me@example.com>".into()],
            subject: t.subject.into(),
            body_text: format!("{}.", t.subject),
            is_read: t.read,
            received_at: now - t.ago_h * H,
            headers,
            ..Default::default()
        },
        t.c,
    )?;
    c.execute(
        "UPDATE threads SET notice_kind = ?2 WHERE gm_thrid = ?1",
        params![t.id, t.kind],
    )?;
    Ok(())
}

/// (from, group_key, list_id, action, container, unopened, opened, age_h)
type Log = (
    &'static str,
    Option<&'static str>,
    Option<&'static str>,
    &'static str,
    &'static str,
    i64,
    i64,
    i64,
);

#[rustfmt::skip]
const LOG: &[Log] = &[
    // Stripe is Finance (double bar): 8 deletes, 7 unopened.
    ("noreply@stripe.com", None, None, "delete", "needs-answer", 7, 1, 30),
    ("digest@dev.example", None, Some("<digest.dev.example>"), "done", "feed", 6, 0, 20),
    // One below the Done-from-Needs-answer bar (5): thread 9941 crosses it.
    ("desk@coworking.example", None, None, "done", "needs-answer", 0, 4, 48),
    // Below every bar: one Done of Printful.
    ("news@printful.example", None, Some("<news.printful.example>"), "done", "feed", 1, 0, 10),
];

fn log(c: &Connection, now: i64) -> DbResult<()> {
    let mut n = 0_i64;
    for &(from, group, list, action, container, unopened, opened, age_h) in LOG {
        let domain = from.rsplit('@').next().unwrap_or_default();
        for i in 0..unopened + opened {
            c.execute(
                "INSERT INTO triage_log (at, gm_thrid, from_addr, domain, group_key, list_id, kind,
                     action, container, opened, age_secs, via)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, ?7, ?8, ?9, ?10, 'key')",
                params![
                    now - (i + 1) * 2 * DAY,
                    95_000 + n,
                    from,
                    domain,
                    group,
                    list,
                    action,
                    container,
                    i >= unopened,
                    age_h * H
                ],
            )?;
            n += 1;
        }
    }
    Ok(())
}

pub fn seed(db: &Db) -> anyhow::Result<()> {
    let now = now_unix();
    db.with_conn(|c| {
        for t in THREADS {
            put(c, t, now)?;
        }
        let g = Group {
            kind: "github".into(),
            key: CI_STACK.into(),
            title: "acme/app".into(),
        };
        for id in [9911, 9912] {
            wf::set_group(c, id, Some(&g))?;
        }
        for id in [9930, 9931, 9932] {
            thread_state::set_todo(c, id, true, Some("needs-answer"))?;
        }
        log(c, now)?;
        Ok(())
    })?;
    Ok(())
}
