//! Delete proposals (v16 WP-B): the delete history is written at commit, proposals land in
//! the "To be deleted" section, and the trash / keep routes recompute on the server.

mod common;
use common::router;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db, delete_log, now_unix};
use email_server::imap::{ImapCommand, MoveDest};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use http_body_util::BodyExt;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

const NEWS: &str = "deals@shop.example";

struct Ctx {
    app: Router,
    state: AppState,
    imap_rx: mpsc::Receiver<ImapCommand>,
}

fn ctx(delay: u64) -> Ctx {
    let toml = format!(
        "[server]\nauth_token_env = \"PATH\"\n[gmail]\nusername = \"me@gmail.com\"\n\
         [workflow]\ntrash_delay_secs = {delay}\n"
    );
    let cfg = Arc::new(Config::from_toml_str(&toml).unwrap());
    let (ui_tx, _) = broadcast::channel(256);
    let (imap_tx, imap_rx) = mpsc::channel(256);
    let state = AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    };
    Ctx {
        app: router(state.clone()),
        state,
        imap_rx,
    }
}

struct Msg<'a> {
    id: i64,
    thrid: i64,
    from: &'a str,
    to: &'a [&'a str],
    read: bool,
    labels: &'a [&'a str],
    unsub: bool,
}

fn msg(id: i64, from: &str) -> Msg<'_> {
    Msg {
        id,
        thrid: id,
        from,
        to: &["me@gmail.com"],
        read: false,
        labels: &["\\Inbox"],
        unsub: true,
    }
}

fn put(state: &AppState, m: Msg<'_>, c: Container) {
    state
        .db
        .with_conn(|conn| {
            let mut headers = email_server::workflow::Headers::new();
            if m.unsub {
                headers.insert("list-unsubscribe".into(), "<mailto:u@shop.example>".into());
            }
            let n = NewMessage {
                gm_msgid: m.id,
                gm_thrid: m.thrid,
                imap_uid: m.id as u32,
                message_id_header: format!("<m{}@x>", m.id),
                from_addr: m.from.into(),
                to_addrs: m.to.iter().map(|s| s.to_string()).collect(),
                subject: format!("Deal {}", m.id),
                body_text: "x".into(),
                is_read: m.read,
                labels: m.labels.iter().map(|s| s.to_string()).collect(),
                received_at: now_unix() - 3600 + m.id,
                headers,
                ..Default::default()
            };
            upsert_message(conn, &n, c)?;
            Ok(())
        })
        .unwrap();
}

/// Five earlier unopened deletes of `from` in the history.
fn history(state: &AppState, from: &str, base: i64) {
    for i in 0..5 {
        put(state, msg(base + i, from), Container::Feed);
    }
    state
        .db
        .with_conn(|c| {
            for i in 0..5 {
                delete_log::record(c, base + i, &["me@gmail.com".into()], now_unix())?;
                c.execute("DELETE FROM threads WHERE gm_thrid = ?1", [base + i])?;
            }
            Ok(())
        })
        .unwrap();
}

fn log_rows(state: &AppState) -> i64 {
    state
        .db
        .with_conn(|c| Ok(c.query_row("SELECT COUNT(*) FROM delete_log", [], |r| r.get(0))?))
        .unwrap()
}

async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    body: &str,
    json: bool,
) -> (StatusCode, String) {
    let mut req = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(header::COOKIE, common::cookie());
    if json {
        req = req.header(header::ACCEPT, "application/json");
    }
    let res = app
        .clone()
        .oneshot(req.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let st = res.status();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (st, String::from_utf8_lossy(&b).into_owned())
}

async fn ack_move(rx: &mut mpsc::Receiver<ImapCommand>) -> (i64, MoveDest) {
    match tokio::time::timeout(Duration::from_secs(5), rx.recv()).await {
        Ok(Some(ImapCommand::MoveOut {
            gm_thrid,
            dest,
            ack,
            ..
        })) => {
            ack.send(Ok(())).unwrap();
            (gm_thrid, dest)
        }
        other => panic!("expected MoveOut, got {other:?}"),
    }
}

async fn wait_log(state: &AppState, n: i64) {
    for _ in 0..100 {
        if log_rows(state) == n {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("delete_log has {} rows, want {n}", log_rows(state));
}

/// The "To be deleted" section of a container page, if any.
fn section(html: &str) -> Option<&str> {
    html.find("class=\"proposed\"").map(|i| &html[i..])
}

#[tokio::test]
async fn commit_writes_a_log_row_and_undo_writes_none() {
    let mut c = ctx(0);
    put(&c.state, msg(1, NEWS), Container::Feed);
    let (st, b) = call(&c.app, "POST", "/threads/1/trash", "", false).await;
    assert_eq!(st, StatusCode::OK, "{b}");
    assert_eq!(ack_move(&mut c.imap_rx).await, (1, MoveDest::Trash));
    wait_log(&c.state, 1).await;
    let (from, opened, via): (String, bool, bool) = c
        .state
        .db
        .with_conn(|x| {
            Ok(x.query_row(
                "SELECT from_addr, opened, via_proposal FROM delete_log",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?)
        })
        .unwrap();
    assert_eq!((from.as_str(), opened, via), (NEWS, false, false));

    // An undone delete never reaches commit.
    let c2 = ctx(3600);
    put(&c2.state, msg(2, NEWS), Container::Feed);
    call(&c2.app, "POST", "/threads/2/trash", "", false).await;
    let (st, _) = call(&c2.app, "POST", "/threads/2/untrash", "", false).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(email_server::trash::sweep(&c2.state).await, 0);
    assert_eq!(log_rows(&c2.state), 0);
}

#[tokio::test]
async fn reported_spam_is_not_logged() {
    let mut c = ctx(0);
    put(&c.state, msg(1, NEWS), Container::Feed);
    let (st, b) = call(&c.app, "POST", "/threads/1/spam", "", false).await;
    assert_eq!(st, StatusCode::OK, "{b}");
    assert_eq!(ack_move(&mut c.imap_rx).await, (1, MoveDest::Junk));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(log_rows(&c.state), 0);
}

#[tokio::test]
async fn sixth_mail_is_proposed_at_the_bottom() {
    let c = ctx(3600);
    history(&c.state, NEWS, 100);
    put(&c.state, msg(6, NEWS), Container::Feed);
    put(&c.state, msg(7, "other@else.example"), Container::Feed);
    let (st, html) = call(&c.app, "GET", "/containers/feed", "", false).await;
    assert_eq!(st, StatusCode::OK);
    let sec = section(&html).expect("no To be deleted section");
    assert!(sec.contains("To be deleted"));
    assert!(sec.contains("data-thrid=\"6\""));
    assert!(sec.contains("5 of 5 deleted unopened"));
    assert!(sec.contains("data-act=\"delete-proposed\""));
    // Not in the main list, and the other sender is not in the section.
    let main = &html[..html.find("class=\"proposed\"").unwrap()];
    assert!(!main.contains("data-thrid=\"6\""));
    assert!(main.contains("data-thrid=\"7\""));
    assert!(!sec.contains("data-thrid=\"7\""));
    // Done never shows the section; /view/proposed lists it.
    let (_, page) = call(&c.app, "GET", "/view/proposed", "", false).await;
    assert!(page.contains("data-thrid=\"6\""));
    assert!(page.contains(NEWS));
}

#[tokio::test]
async fn own_replied_human_and_labelled_mail_never_proposed() {
    let c = ctx(3600);
    history(&c.state, NEWS, 100);
    history(&c.state, "pat@human.example", 200);
    // Labelled.
    put(
        &c.state,
        Msg {
            labels: &["\\Inbox", "Receipts"],
            ..msg(1, NEWS)
        },
        Container::Feed,
    );
    // Read.
    put(
        &c.state,
        Msg {
            read: true,
            ..msg(2, NEWS)
        },
        Container::Feed,
    );
    // A thread with a message of mine.
    put(&c.state, msg(3, NEWS), Container::Feed);
    put(
        &c.state,
        Msg {
            thrid: 3,
            to: &[NEWS],
            read: true,
            unsub: false,
            ..msg(4, "me@gmail.com")
        },
        Container::Feed,
    );
    // Human sender in Needs answer.
    put(
        &c.state,
        Msg {
            unsub: false,
            ..msg(5, "pat@human.example")
        },
        Container::NeedsAnswer,
    );
    // A sender I wrote to (elsewhere).
    history(&c.state, "club@list.example", 300);
    put(&c.state, msg(6, "club@list.example"), Container::Feed);
    put(
        &c.state,
        Msg {
            to: &["club@list.example"],
            read: true,
            unsub: false,
            ..msg(7, "me@gmail.com")
        },
        Container::Done,
    );
    for v in ["feed", "needs-answer"] {
        let (_, html) = call(&c.app, "GET", &format!("/containers/{v}"), "", false).await;
        assert!(section(&html).is_none(), "{v}: {html}");
    }
    // Replying to NEWS (thread 3) made it a sender I wrote to: thread 9 is not proposed
    // either. Sanity: a plain unread mail of a sender I never wrote to is.
    put(&c.state, msg(9, NEWS), Container::Feed);
    history(&c.state, "promo@store.example", 400);
    put(&c.state, msg(8, "promo@store.example"), Container::Feed);
    let (_, html) = call(&c.app, "GET", "/containers/feed", "", false).await;
    let sec = section(&html).unwrap();
    assert!(sec.contains("data-thrid=\"8\""));
    for id in [1, 3, 5, 6, 9] {
        assert!(!sec.contains(&format!("data-thrid=\"{id}\"")), "{id}");
    }
}

#[tokio::test]
async fn trash_route_recomputes_and_queues_gmail_trash() {
    let mut c = ctx(0);
    history(&c.state, NEWS, 100);
    put(&c.state, msg(6, NEWS), Container::Feed);
    put(&c.state, msg(7, "other@else.example"), Container::Feed);
    let (st, b) = call(
        &c.app,
        "POST",
        "/proposals/trash",
        "view=feed&ids=6,7,999",
        true,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{b}");
    let v: serde_json::Value = serde_json::from_str(&b).unwrap();
    assert_eq!(v["trashed"], serde_json::json!([6]));
    assert_eq!(ack_move(&mut c.imap_rx).await, (6, MoveDest::Trash));
    wait_log(&c.state, 6).await;
    let via: i64 = c
        .state
        .db
        .with_conn(|x| {
            Ok(x.query_row(
                "SELECT via_proposal FROM delete_log WHERE gm_thrid = 6",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(via, 1);
    // Thread 7 stays.
    let (_, html) = call(&c.app, "GET", "/containers/feed", "", false).await;
    assert!(html.contains("data-thrid=\"7\""));
    // A wrong view is refused.
    let (st, _) = call(&c.app, "POST", "/proposals/trash", "view=done&ids=7", true).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn keep_removes_and_second_keep_silences_the_key() {
    let c = ctx(3600);
    history(&c.state, NEWS, 100);
    put(&c.state, msg(6, NEWS), Container::Feed);
    let (st, b) = call(&c.app, "POST", "/proposals/keep", "thrid=6", true).await;
    assert_eq!(st, StatusCode::OK, "{b}");
    let v: serde_json::Value = serde_json::from_str(&b).unwrap();
    assert_eq!(v["keys"], serde_json::json!([format!("from:{NEWS}")]));
    let (_, html) = call(&c.app, "GET", "/containers/feed", "", false).await;
    assert!(section(&html).is_none());
    // Key paused: a new mail is not proposed now; after 30 days it would be.
    put(&c.state, msg(8, NEWS), Container::Feed);
    let (_, html) = call(&c.app, "GET", "/containers/feed", "", false).await;
    assert!(section(&html).is_none());
    let back = now_unix() + email_server::proposals::KEEP_OFF + 1;
    let me = vec!["me@gmail.com".to_string()];
    let p = c
        .state
        .db
        .with_conn(|x| delete_log::propose(x, &me, &[8], back))
        .unwrap();
    assert!(p.contains_key(&8));
    // Second Keep on the key: never again.
    c.state
        .db
        .with_conn(|x| delete_log::keep(x, 8, Some(&format!("from:{NEWS}")), back))
        .unwrap();
    put(&c.state, msg(9, NEWS), Container::Feed);
    let p = c
        .state
        .db
        .with_conn(|x| delete_log::propose(x, &me, &[9], back))
        .unwrap();
    assert!(p.is_empty());
    // Forget clears it.
    let (st, _) = call(
        &c.app,
        "POST",
        "/proposals/forget",
        &format!("key=from:{NEWS}"),
        true,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (_, page) = call(&c.app, "GET", "/view/proposed", "", false).await;
    assert!(!page.contains(&format!("data-key=\"from:{NEWS}\"")));
}

#[tokio::test]
async fn list_with_only_proposals_shows_them_not_the_empty_state() {
    // Owner case 2026-12-31: Records said 6 but showed "No records yet"; every thread there was
    // proposed for deletion, and the full-height empty state pushed the section off screen.
    let c = ctx(3600);
    history(&c.state, NEWS, 100);
    put(&c.state, msg(6, NEWS), Container::PaperTrail);
    let (st, html) = call(&c.app, "GET", "/containers/paper-trail", "", false).await;
    assert_eq!(st, StatusCode::OK);
    let sec = section(&html).expect("no To be deleted section");
    assert!(sec.contains("data-thrid=\"6\""));
    assert!(!html.contains("No records yet"), "{html}");
}
