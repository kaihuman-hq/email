//! Delete proposals demo (v16 WP-B): 40 `delete_log` rows (two senders, one stack, one
//! list, plus near misses) and threads 370-379: six proposed (Feed 4, Records 2) and two
//! near misses (a human sender in Needs answer, a Finance sender below its stricter bar).

use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::workflow as wf;
use email_server::db::{Container, Db, DbResult, now_unix};
use email_server::workflow::{Group, Headers};
use rusqlite::{Connection, params};

const DAY: i64 = 86_400;

/// (from, group_key, list_id, category, container, unopened, opened)
type Hist<'a> = (
    &'a str,
    Option<&'a str>,
    Option<&'a str>,
    &'a str,
    &'a str,
    i64,
    i64,
);

const HISTORY: &[Hist<'static>] = &[
    (
        "deals@shopmart.example",
        None,
        None,
        "shopping",
        "feed",
        8,
        0,
    ),
    (
        "weekly@techdigest.example",
        None,
        None,
        "news",
        "feed",
        9,
        1,
    ),
    (
        "alerts@pricewatch.example",
        Some(STACK),
        None,
        "shopping",
        "paper-trail",
        8,
        0,
    ),
    (
        "offers@travelco.example",
        None,
        Some("offers.travelco.example"),
        "travel",
        "feed",
        1,
        0,
    ),
    (
        "jo@friends.example",
        None,
        None,
        "personal",
        "needs-answer",
        0,
        0,
    ),
    (
        "statements@bank.example",
        None,
        None,
        "finance",
        "paper-trail",
        7,
        0,
    ),
];

const STACK: &str = "tpl:pricewatch.example:price drop on …";

fn history(c: &Connection) -> DbResult<usize> {
    let now = now_unix();
    let mut n = 0;
    // The human sender: 0 / 0 above; 6 unopened deletes, never proposed (Needs answer).
    let rows = HISTORY.iter().map(|h| {
        if h.0 == "jo@friends.example" {
            (h.0, h.1, h.2, h.3, h.4, 6, 0)
        } else {
            *h
        }
    });
    for (from, group, list, cat, container, du, dopen) in rows {
        let domain = from.rsplit('@').next().unwrap_or_default();
        for i in 0..du + dopen {
            c.execute(
                "INSERT INTO delete_log (at, gm_thrid, from_addr, domain, group_key, list_id,
                     category, container, opened, age_secs, via_proposal)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 0)",
                params![
                    now - (i + 1) * 3 * DAY,
                    90_000 + n as i64,
                    from,
                    domain,
                    group,
                    list,
                    cat,
                    container,
                    i >= du,
                    2 * DAY
                ],
            )?;
            n += 1;
        }
    }
    Ok(n)
}

struct T<'a> {
    id: i64,
    c: Container,
    from: (&'a str, &'a str),
    subject: &'a str,
    body: &'a str,
    ago_h: i64,
    unsub: bool,
    read: bool,
}

fn put(conn: &mut Connection, t: &T<'_>) -> DbResult<()> {
    let mut headers = Headers::new();
    if t.unsub {
        let d = t.from.1.rsplit('@').next().unwrap_or("x.example");
        headers.insert("list-unsubscribe".into(), format!("<mailto:unsub@{d}>"));
    }
    let id = 7000 + t.id;
    upsert_message(
        conn,
        &NewMessage {
            gm_msgid: id,
            gm_thrid: t.id,
            imap_uid: id as u32,
            message_id_header: format!("<p{id}@demo.example>"),
            from_addr: t.from.1.into(),
            from_name: t.from.0.into(),
            to_addrs: vec!["Sam Example <me@example.com>".into()],
            subject: t.subject.into(),
            body_text: t.body.into(),
            is_read: t.read,
            received_at: now_unix() - t.ago_h * 3600,
            headers,
            ..Default::default()
        },
        t.c,
    )?;
    Ok(())
}

pub fn seed(db: &Db) -> anyhow::Result<()> {
    use Container::{Feed, NeedsAnswer, PaperTrail};
    let shop = ("ShopMart", "deals@shopmart.example");
    let digest = ("Tech Digest", "weekly@techdigest.example");
    let price = ("PriceWatch", "alerts@pricewatch.example");
    let threads = [
        T {
            id: 370,
            c: Feed,
            from: shop,
            subject: "Flash sale: 40% off kitchen gear",
            body: "Today only. Free shipping over 30 €.",
            ago_h: 3,
            unsub: true,
            read: false,
        },
        T {
            id: 371,
            c: Feed,
            from: shop,
            subject: "Your weekend picks are here",
            body: "Handpicked deals for you.",
            ago_h: 27,
            unsub: true,
            read: false,
        },
        T {
            id: 372,
            c: Feed,
            from: shop,
            subject: "Last chance: spring clearance",
            body: "Ends at midnight.",
            ago_h: 52,
            unsub: true,
            read: false,
        },
        T {
            id: 373,
            c: Feed,
            from: digest,
            subject: "This week in tech: 12 links",
            body: "Chips, browsers and a new database.",
            ago_h: 30,
            unsub: true,
            read: false,
        },
        T {
            id: 374,
            c: PaperTrail,
            from: price,
            subject: "Price drop on Espresso machine X2",
            body: "Now 189 € (was 229 €).",
            ago_h: 8,
            unsub: false,
            read: false,
        },
        T {
            id: 375,
            c: PaperTrail,
            from: price,
            subject: "Price drop on Trail shoes 44",
            body: "Now 79 € (was 99 €).",
            ago_h: 40,
            unsub: false,
            read: false,
        },
        // Near misses: a human in Needs answer, a Finance sender below 0.92 / 8 deletes.
        T {
            id: 376,
            c: NeedsAnswer,
            from: ("Jo Example", "jo@friends.example"),
            subject: "Saturday?",
            body: "Are you in for the hike?",
            ago_h: 5,
            unsub: false,
            read: false,
        },
        T {
            id: 377,
            c: PaperTrail,
            from: ("Example Bank", "statements@bank.example"),
            subject: "Your statement is ready",
            body: "Statement for November.",
            ago_h: 20,
            unsub: false,
            read: false,
        },
        // Read mail of a deleting sender: kept, so not proposed.
        T {
            id: 378,
            c: Feed,
            from: shop,
            subject: "Order confirmation 55102",
            body: "Thanks for your order.",
            ago_h: 70,
            unsub: true,
            read: true,
        },
        T {
            id: 379,
            c: Feed,
            from: ("Travelco", "offers@travelco.example"),
            subject: "City breaks from 99 €",
            body: "Three nights, flights included.",
            ago_h: 15,
            unsub: true,
            read: false,
        },
    ];
    db.with_conn(|c| {
        history(c)?;
        for t in &threads {
            put(c, t)?;
        }
        let g = Group {
            kind: "auto".into(),
            key: STACK.into(),
            title: "Price drop on …".into(),
        };
        for id in [374, 375] {
            wf::set_group(c, id, Some(&g))?;
        }
        Ok(())
    })?;
    Ok(())
}
