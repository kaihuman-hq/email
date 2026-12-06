//! Quick filters (`?f=`) on every thread list: applied in SQL before the page limit,
//! chips with pressed state, "N of M" header and a filtered empty state.

mod common;
use common::router;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db, now_unix};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use http_body_util::BodyExt;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

const DAY: i64 = 86_400;

fn app() -> (Router, AppState) {
    let toml = "[server]\nauth_token_env = \"PATH\"\n[gmail]\nusername = \"me@gmail.com\"\n\
                [providers.cf]\ntype = \"cloudflare\"\naccount_id = \"a\"\napi_token_env = \"X\"\n\
                [[identities]]\nemail = \"me@gmail.com\"\nname = \"Me\"\nprovider = \"cf\"\n";
    let cfg = Arc::new(Config::from_toml_str(toml).unwrap());
    let (ui_tx, _) = broadcast::channel(16);
    let (imap_tx, _rx) = mpsc::channel(16);
    std::mem::forget(_rx);
    let state = AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    };
    (router(state.clone()), state)
}

struct M<'a> {
    msgid: i64,
    thrid: i64,
    from: &'a str,
    to: &'a str,
    ago: i64,
    read: bool,
    attach: bool,
}

fn add(state: &AppState, m: M<'_>, labels: &[&str]) {
    state
        .db
        .with_conn(|c| {
            let n = NewMessage {
                gm_msgid: m.msgid,
                gm_thrid: m.thrid,
                imap_uid: m.msgid as u32,
                message_id_header: format!("<m{}@x>", m.msgid),
                from_addr: m.from.into(),
                to_addrs: vec![m.to.into()],
                subject: format!("walrus {}", m.thrid),
                body_text: "walrus body".into(),
                is_read: m.read,
                has_attachments: m.attach,
                labels: labels.iter().map(|s| s.to_string()).collect(),
                received_at: now_unix() - m.ago,
                ..Default::default()
            };
            upsert_message(c, &n, Container::Feed)?;
            Ok(())
        })
        .unwrap();
}

/// Threads: 1 known (I wrote to friend), read, recent; 2 unread, attachment, old;
/// 3 unread, 3 days, needs you; 4 read, 20 days, attachment. All labeled Work.
fn seed(state: &AppState) {
    let w = &["Work"];
    add(
        state,
        M {
            msgid: 1,
            thrid: 1,
            from: "me@gmail.com",
            to: "friend@x.com",
            ago: 3600,
            read: true,
            attach: false,
        },
        w,
    );
    add(
        state,
        M {
            msgid: 2,
            thrid: 1,
            from: "friend@x.com",
            to: "me@gmail.com",
            ago: 1800,
            read: true,
            attach: false,
        },
        w,
    );
    add(
        state,
        M {
            msgid: 3,
            thrid: 2,
            from: "s@y.com",
            to: "me@gmail.com",
            ago: 30 * DAY,
            read: false,
            attach: true,
        },
        w,
    );
    add(
        state,
        M {
            msgid: 4,
            thrid: 3,
            from: "t@y.com",
            to: "me@gmail.com",
            ago: 3 * DAY,
            read: false,
            attach: false,
        },
        w,
    );
    add(
        state,
        M {
            msgid: 5,
            thrid: 4,
            from: "u@y.com",
            to: "me@gmail.com",
            ago: 20 * DAY,
            read: true,
            attach: true,
        },
        w,
    );
    state
        .db
        .with_conn(|c| {
            c.execute("UPDATE threads SET needs_action = 1 WHERE gm_thrid = 3", [])?;
            Ok(())
        })
        .unwrap();
}

fn cookie() -> String {
    let hex: String = std::env::var("PATH")
        .unwrap()
        .bytes()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("mail_session={hex}")
}

async fn get(app: &Router, uri: &str) -> String {
    let req = Request::builder()
        .uri(uri)
        .header(header::COOKIE, cookie())
        .header("hx-request", "true")
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK, "{uri}");
    let b = res.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8_lossy(&b).into_owned()
}

fn ids(html: &str) -> Vec<i64> {
    let mut out: Vec<i64> = html
        .split("data-thrid=\"")
        .skip(1)
        .filter_map(|s| s.split('"').next()?.parse().ok())
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

#[tokio::test]
async fn each_token_filters_a_container() {
    let (app, state) = app();
    seed(&state);
    for (f, want) in [
        ("", vec![1, 2, 3, 4]),
        ("unread", vec![2, 3]),
        ("read", vec![1, 4]),
        ("attach", vec![2, 4]),
        ("known", vec![1]),
        ("old", vec![2, 4]),
        ("day", vec![1]),
        ("needs", vec![3]),
        ("bogus", vec![1, 2, 3, 4]),
    ] {
        let h = get(&app, &format!("/containers/feed?f={f}")).await;
        assert_eq!(ids(&h), want, "f={f}");
    }
}

#[tokio::test]
async fn combined_filters_and_header_count() {
    let (app, state) = app();
    seed(&state);
    let h = get(&app, "/containers/feed?f=unread,attach").await;
    assert_eq!(ids(&h), vec![2]);
    assert!(h.contains("1 of 4"), "{h}");
    // Chips: pressed state and toggle URLs (token removed / added, canonical order).
    assert!(
        h.contains(r#"aria-pressed="true" data-f="unread" hx-get="/containers/feed?f=attach""#),
        "{h}"
    );
    assert!(
        h.contains(r#"aria-pressed="false" data-f="read" hx-get="/containers/feed?f=read,attach""#),
        "{h}"
    );
    assert!(
        h.contains(
            r#"aria-pressed="false" data-f="needs" hx-get="/containers/feed?f=unread,attach,needs""#
        ),
        "{h}"
    );
    assert!(
        h.contains(r#"data-f="clear" hx-get="/containers/feed""#),
        "{h}"
    );
    // Unfiltered: no clear chip, no "of".
    let h = get(&app, "/containers/feed").await;
    assert!(h.contains(r#"aria-pressed="false" data-f="unread""#), "{h}");
    assert!(!h.contains(r#"data-f="clear""#), "{h}");
    assert!(!h.contains(" of 4"), "{h}");
    // Nothing matches: filtered empty state with a clear action.
    let h = get(&app, "/containers/feed?f=known,old").await;
    assert!(ids(&h).is_empty());
    assert!(h.contains("Nothing matches these filters"), "{h}");
    assert!(h.contains("0 of 4"), "{h}");
}

#[tokio::test]
async fn filters_apply_to_views_and_search() {
    let (app, state) = app();
    seed(&state);
    let h = get(&app, "/view/label?label=Work&f=unread").await;
    assert_eq!(ids(&h), vec![2, 3]);
    assert!(h.contains("2 of 4"), "{h}");
    assert!(
        h.contains(r#"data-f="unread" hx-get="/view/label?label=Work""#),
        "{h}"
    );
    let h = get(&app, "/view/needs-action?f=old").await;
    assert!(ids(&h).is_empty());
    assert!(h.contains("Nothing matches these filters"), "{h}");
    let h = get(&app, "/view/needs-action?f=day").await;
    assert!(ids(&h).is_empty());
    let h = get(&app, "/view/needs-action?f=unread").await;
    assert_eq!(ids(&h), vec![3]);
    // Search: legacy `f` tokens become operators in the query (v11-b).
    let h = get(&app, "/search?q=walrus&f=attach").await;
    let mut got = ids(&h);
    got.sort();
    assert_eq!(got, vec![2, 4]);
    assert!(
        h.contains(r#"data-search-q="walrus has:attachment""#),
        "{h}"
    );
    assert!(
        h.contains(r#"aria-pressed="true" data-f="attach" hx-get="/search?q=walrus""#),
        "{h}"
    );
    let h = get(&app, "/search?q=walrus%20has%3Aattachment").await;
    let mut again = ids(&h);
    again.sort();
    assert_eq!(again, vec![2, 4]);
}

#[tokio::test]
async fn filter_applies_before_page_limit() {
    let (app, state) = app();
    // 120 read threads (newer) and 1 unread (oldest): a filter after LIMIT 100 would miss it.
    for i in 0..120 {
        add(
            &state,
            M {
                msgid: 1000 + i,
                thrid: 1000 + i,
                from: "a@b.c",
                to: "me@gmail.com",
                ago: 60 + i,
                read: true,
                attach: false,
            },
            &[],
        );
    }
    add(
        &state,
        M {
            msgid: 9,
            thrid: 9,
            from: "a@b.c",
            to: "me@gmail.com",
            ago: 9 * DAY,
            read: false,
            attach: false,
        },
        &[],
    );
    let h = get(&app, "/containers/feed?f=unread").await;
    assert_eq!(ids(&h), vec![9]);
    assert!(h.contains("1 of 121"), "{h}");
}
