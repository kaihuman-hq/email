//! `GET /api/v1/widget?tzo=`: compact snapshot for iOS widgets.

mod common;
use common::router;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db, workflow as wf};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use http_body_util::BodyExt;
use serde_json::Value;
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

fn add(st: &AppState, id: i64, c: Container, needs: bool) {
    st.db
        .with_conn(|conn| {
            let m = NewMessage {
                gm_msgid: id,
                gm_thrid: id,
                imap_uid: id as u32,
                message_id_header: format!("<m{id}@x>"),
                from_addr: format!("s{}@x.example", id % 3),
                from_name: if id % 2 == 0 {
                    "Ann".into()
                } else {
                    String::new()
                },
                to_addrs: vec!["me@gmail.com".into()],
                subject: format!("subject {id}"),
                body_text: "hi".into(),
                received_at: 1_700_000_000 + id,
                ..Default::default()
            };
            upsert_message(conn, &m, c)?;
            if needs {
                wf::set_needs_action(conn, id, true)?;
            }
            Ok(())
        })
        .unwrap();
}

async fn get(app: &Router, uri: &str, auth: bool) -> (StatusCode, Value) {
    let mut b = Request::get(uri);
    if auth {
        b = b.header(header::AUTHORIZATION, common::bearer());
    }
    let res = app
        .clone()
        .oneshot(b.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let st = res.status();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (st, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

#[tokio::test]
async fn widget_shape_and_counts() {
    let (app, st) = ctx();
    for i in 1..=5 {
        add(&st, i, Container::NeedsAnswer, true);
    }
    add(&st, 6, Container::Waiting, false);
    add(&st, 7, Container::Screener, false);
    add(&st, 8, Container::Screener, false);
    let (code, v) = get(&app, "/api/v1/widget?tzo=-60", true).await;
    assert_eq!(code, StatusCode::OK, "{v}");
    assert_eq!(v["v"], 1);
    assert!(v["at"].as_i64().unwrap() > 1_700_000_000);
    assert_eq!(v["needs_you"], 5);
    assert_eq!(v["needs_answer"]["total"], 5);
    assert!(v["needs_answer"]["unread"].is_number());
    assert_eq!(v["waiting"]["total"], 1);
    assert_eq!(v["todos"]["total"], 0);
    assert_eq!(v["screener"]["senders"], 2);
    assert!(v["open"].is_number());
    assert!(v["zero"]["streak"].is_number() && v["zero"]["best"].is_number());
    assert!(v["zero"]["done_today"].is_boolean());
    let top = v["top"].as_array().unwrap();
    assert_eq!(top.len(), 3);
    for t in top {
        assert!(t["id"].is_string());
        assert!(!t["from"].as_str().unwrap().is_empty());
        assert!(t["subject"].as_str().unwrap().starts_with("subject "));
        assert!(t["at"].is_number() && t["unread"].is_boolean());
    }
}

#[tokio::test]
async fn widget_empty_has_no_agenda_and_no_top() {
    let (app, _st) = ctx();
    let (code, v) = get(&app, "/api/v1/widget", true).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(v["agenda"].as_array().unwrap().len(), 0);
    assert_eq!(v["top"].as_array().unwrap().len(), 0);
    assert_eq!(v["needs_answer"]["total"], 0);
    assert_eq!(v["screener"]["senders"], 0);
}

#[tokio::test]
async fn widget_requires_auth() {
    let (app, st) = ctx();
    common::api_guard(&app, &st, &[("GET", "/api/v1/widget")]).await;
    let (code, _) = get(&app, "/api/v1/widget", false).await;
    assert_eq!(code, StatusCode::UNAUTHORIZED);
}
