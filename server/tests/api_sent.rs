//! Mobile Sent view (`GET /api/v1/list/sent`): threads holding a message from one of my
//! addresses, newest sent message first, keyset paged, recipients in `to`.

mod common;
use common::router;
use std::collections::HashSet;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db, trash};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use email_server::web::api::model::{Item, ListPage, Thread};
use http_body_util::BodyExt;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

fn ctx() -> (Router, AppState) {
    let toml = "[server]\nauth_token_env = \"PATH\"\n[gmail]\nusername = \"me@gmail.com\"\n";
    let cfg = Arc::new(Config::from_toml_str(toml).unwrap());
    let (ui_tx, _) = broadcast::channel(64);
    let (imap_tx, imap_rx) = mpsc::channel(64);
    std::mem::forget(imap_rx);
    let state = AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    };
    (router(state.clone()), state)
}

/// One message `msg` in thread `thr` from `from`, to `to` (+ `cc`), at `at`.
fn msg(st: &AppState, thr: i64, msg: i64, from: &str, to: &[&str], cc: &[&str], at: i64) {
    st.db
        .with_conn(|conn| {
            let m = NewMessage {
                gm_msgid: msg,
                gm_thrid: thr,
                imap_uid: msg as u32,
                message_id_header: format!("<m{msg}@x>"),
                from_addr: from.into(),
                from_name: String::new(),
                to_addrs: to.iter().map(|s| s.to_string()).collect(),
                cc_addrs: cc.iter().map(|s| s.to_string()).collect(),
                subject: format!("subject {thr}"),
                body_text: "hi".into(),
                received_at: at,
                ..Default::default()
            };
            upsert_message(conn, &m, Container::Done)?;
            Ok(())
        })
        .unwrap();
}

async fn raw(app: &Router, uri: &str) -> (StatusCode, String) {
    let req = Request::get(uri)
        .header(header::AUTHORIZATION, common::bearer())
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let st = res.status();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (st, String::from_utf8_lossy(&body).into_owned())
}

async fn page(app: &Router, uri: &str) -> ListPage {
    let (st, b) = raw(app, uri).await;
    assert_eq!(st, StatusCode::OK, "{uri}: {b}");
    serde_json::from_str(&b).unwrap_or_else(|e| panic!("{uri}: {e}: {b}"))
}

/// Every page of `/list/sent` with `n=2`, threads in order, no repeats.
async fn all(app: &Router) -> Vec<Thread> {
    let mut out = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..20 {
        let uri = match &after {
            Some(a) => format!("/api/v1/list/sent?n=2&after={a}"),
            None => "/api/v1/list/sent?n=2".to_string(),
        };
        let p = page(app, &uri).await;
        for i in p.items {
            match i {
                Item::Thread(t) => out.push(t),
                Item::Stack(_) => panic!("sent is flat"),
            }
        }
        match p.next {
            Some(n) => after = Some(n),
            None => {
                let ids: HashSet<_> = out.iter().map(|t| t.id.clone()).collect();
                assert_eq!(ids.len(), out.len(), "repeats");
                return out;
            }
        }
    }
    panic!("runaway paging")
}

fn seed(st: &AppState) {
    // 1: only foreign mail.
    msg(st, 1, 11, "ann@x.example", &["me@gmail.com"], &[], 500);
    // 2: foreign, then my reply at 200.
    msg(st, 2, 21, "bob@x.example", &["me@gmail.com"], &[], 100);
    msg(
        st,
        2,
        22,
        "me@gmail.com",
        &["Bob <bob@x.example>"],
        &[],
        200,
    );
    // 3: mine at 300 (address in another case), a foreign answer at 400.
    msg(
        st,
        3,
        31,
        "Me@Gmail.com",
        &["\"Cleo Day\" <cleo@x.example>"],
        &["dan@x.example", "me@gmail.com"],
        300,
    );
    msg(st, 3, 32, "cleo@x.example", &["me@gmail.com"], &[], 400);
    // 4: a note to myself at 150.
    msg(st, 4, 41, "me@gmail.com", &["me@gmail.com"], &[], 150);
    // 5: mine but deleted.
    msg(st, 5, 51, "me@gmail.com", &["eve@x.example"], &[], 600);
    st.db.with_conn(|c| trash::trash(c, 5)).unwrap();
}

#[tokio::test]
async fn sent_view_lists_my_threads_newest_sent_first() {
    let (app, st) = ctx();
    seed(&st);
    let got = all(&app).await;
    let ids: Vec<&str> = got.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["3", "2", "4"]);
    // `at` is the time of my newest sent message, not the thread's last message.
    let at: Vec<i64> = got.iter().map(|t| t.at).collect();
    assert_eq!(at, [300, 200, 150]);
    // Recipients of that message (To, then Cc), my own addresses left out.
    let to = |t: &Thread| -> Vec<(String, String)> {
        t.to.iter()
            .map(|w| (w.name.clone(), w.addr.clone()))
            .collect()
    };
    assert_eq!(
        to(&got[0]),
        [
            ("Cleo Day".to_string(), "cleo@x.example".to_string()),
            ("dan".to_string(), "dan@x.example".to_string()),
        ]
    );
    assert_eq!(to(&got[1]), [("Bob".into(), "bob@x.example".into())]);
    // Only my own address: it stays, marked mine.
    assert_eq!(got[2].to.len(), 1);
    assert!(got[2].to[0].mine);
    let p = page(&app, "/api/v1/list/sent").await;
    assert_eq!(p.total, 3);
    let (code, _) = raw(&app, "/api/v1/list/sent?after=x").await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn other_views_carry_no_recipients() {
    let (app, st) = ctx();
    seed(&st);
    let (_, b) = raw(&app, "/api/v1/list/done").await;
    assert!(!b.contains(r#""to":"#), "{b}");
}

#[tokio::test]
async fn sent_view_needs_a_device_token() {
    let (app, st) = ctx();
    common::api_guard(&app, &st, &[("GET", "/api/v1/list/sent")]).await;
}
