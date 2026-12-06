//! Whole-folder bulk: `GET|POST /view/{view}/bulk` (count, done all, delete all).

mod common;
use common::router;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{self, NewMessage, upsert_message};
use email_server::db::{Container, Db};
use email_server::imap::ImapCommand;
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use http_body_util::BodyExt;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

const CFG: &str = "[server]\nauth_token_env = \"PATH\"\n[gmail]\nusername = \"me@gmail.com\"\n\
                   [workflow]\ntrash_delay_secs = 3600\n";

struct Ctx {
    app: Router,
    state: AppState,
    imap_rx: mpsc::Receiver<ImapCommand>,
}

fn ctx() -> Ctx {
    let cfg = Arc::new(Config::from_toml_str(CFG).unwrap());
    let (ui_tx, _) = broadcast::channel(64);
    let (imap_tx, imap_rx) = mpsc::channel(1024);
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

fn add(state: &AppState, n: i64, c: Container, read: bool) {
    state
        .db
        .with_conn(|conn| {
            let m = NewMessage {
                gm_msgid: n,
                gm_thrid: n,
                imap_uid: n as u32,
                message_id_header: format!("<m{n}@x>"),
                from_addr: "a@x.com".into(),
                subject: format!("subject {n}"),
                body_text: "hello".into(),
                is_read: read,
                labels: vec!["\\Inbox".into()],
                received_at: 1_700_000_000 + n,
                ..Default::default()
            };
            upsert_message(conn, &m, c)?;
            Ok(())
        })
        .unwrap();
}

async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    body: &str,
) -> (StatusCode, serde_json::Value) {
    let hex: String = std::env::var("PATH")
        .unwrap()
        .bytes()
        .map(|b| format!("{b:02x}"))
        .collect();
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(header::COOKIE, format!("mail_session={hex}"))
        .header(header::ACCEPT, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let st = res.status();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (
        st,
        serde_json::from_slice(&b).unwrap_or(serde_json::Value::Null),
    )
}

fn container(c: &Ctx, id: i64) -> String {
    c.state
        .db
        .with_conn(|x| Ok(threads::get_thread(x, id)?.unwrap().container))
        .unwrap()
}

#[tokio::test]
async fn count_matches_filters_beyond_a_page() {
    let c = ctx();
    for n in 1..=230 {
        add(&c.state, n, Container::Feed, n % 2 == 0);
    }
    add(&c.state, 999, Container::NeedsAnswer, false);
    let (st, v) = call(&c.app, "GET", "/view/feed/bulk", "").await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["count"], 230);
    let (_, v) = call(&c.app, "GET", "/view/feed/bulk?f=unread", "").await;
    assert_eq!(v["count"], 115);
}

#[tokio::test]
async fn done_all_moves_every_thread_and_mirrors_to_gmail() {
    let mut c = ctx();
    for n in 1..=230 {
        add(&c.state, n, Container::Feed, true);
    }
    add(&c.state, 999, Container::NeedsAnswer, true);
    let (st, v) = call(&c.app, "POST", "/view/feed/bulk", "action=done").await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["threads"], 230);
    assert_eq!(v["moved"].as_array().unwrap().len(), 230);
    assert_eq!(v["moved"][0]["previous"], "feed");
    assert_eq!(container(&c, 230), "done");
    assert_eq!(container(&c, 999), "needs-answer");
    let mut uids = 0;
    while let Ok(cmd) = c.imap_rx.try_recv() {
        match cmd {
            ImapCommand::SetLabels { uids: u, .. } => uids += u.len(),
            other => panic!("unexpected {other:?}"),
        }
    }
    assert_eq!(uids, 230);
}

#[tokio::test]
async fn filters_limit_the_bulk() {
    let c = ctx();
    for n in 1..=10 {
        add(&c.state, n, Container::Feed, n > 4);
    }
    let (_, v) = call(&c.app, "POST", "/view/feed/bulk", "action=done&f=unread").await;
    assert_eq!(v["threads"], 4);
    assert_eq!(container(&c, 1), "done");
    assert_eq!(container(&c, 5), "feed");
}

#[tokio::test]
async fn delete_all_trashes_and_untrash_undoes() {
    let c = ctx();
    for n in 1..=5 {
        add(&c.state, n, Container::Feed, true);
    }
    let (st, v) = call(&c.app, "POST", "/view/feed/bulk", "action=trash").await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["threads"], 5);
    assert_eq!(v["ids"].as_array().unwrap().len(), 5);
    let (_, v) = call(&c.app, "GET", "/view/feed/bulk", "").await;
    assert_eq!(v["count"], 0);
    let (st, _) = call(&c.app, "POST", "/threads/3/untrash", "").await;
    assert_eq!(st, StatusCode::OK);
    let (_, v) = call(&c.app, "GET", "/view/feed/bulk", "").await;
    assert_eq!(v["count"], 1);
}

#[tokio::test]
async fn bad_input_is_rejected() {
    let c = ctx();
    add(&c.state, 1, Container::Screener, false);
    let (st, _) = call(&c.app, "POST", "/view/feed/bulk", "action=nuke").await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, _) = call(&c.app, "POST", "/view/nope/bulk", "action=done").await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, _) = call(&c.app, "POST", "/view/screener/bulk", "action=done").await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}
