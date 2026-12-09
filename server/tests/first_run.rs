//! First run (v21 WP-B): while the backfill runs, empty states say so.

mod common;
use common::router;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::Db;
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use http_body_util::BodyExt;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

fn ctx() -> (Router, AppState) {
    let toml = "[server]\nauth_token_env = \"PATH\"\n[gmail]\nusername = \"me@gmail.com\"\n";
    let cfg = Arc::new(Config::from_toml_str(toml).unwrap());
    let (ui_tx, _) = broadcast::channel(64);
    let (imap_tx, imap_rx) = mpsc::channel(64);
    // Keep the receiver alive: handlers may queue Gmail commands.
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

async fn get(app: &Router, uri: &str) -> (StatusCode, String) {
    let req = Request::get(uri)
        .header(header::COOKIE, common::cookie())
        .header("hx-request", "true")
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let st = res.status();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (st, String::from_utf8_lossy(&body).into_owned())
}

fn backfill(state: &AppState, json: Option<&str>) {
    state
        .db
        .with_conn(|c| {
            match json {
                Some(v) => c.execute(
                    "INSERT OR REPLACE INTO app_kv (key, value) VALUES ('backfill', ?1)",
                    [v],
                )?,
                None => c.execute("DELETE FROM app_kv WHERE key = 'backfill'", [])?,
            };
            Ok(())
        })
        .unwrap();
}

async fn post_tick(app: &Router) -> String {
    let day = email_server::db::zero::day_str(email_server::db::zero::utc_day(
        email_server::db::now_unix(),
    ));
    let req = Request::post("/zero/tick")
        .header(header::COOKIE, common::cookie())
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(format!("day={day}")))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    String::from_utf8_lossy(&res.into_body().collect().await.unwrap().to_bytes()).into_owned()
}

#[tokio::test]
async fn syncing_list_and_facts_say_getting_your_mail() {
    let (app, state) = ctx();
    backfill(&state, Some(r#"{"done":false,"stored":1240}"#));
    let (_, h) = get(&app, "/containers/needs-answer").await;
    assert!(
        h.contains("Getting your mail") && h.contains("1,240 messages so far"),
        "{h}"
    );
    assert!(!h.contains("caught up") && !h.contains("Inbox zero"), "{h}");
    assert!(h.contains("first-guide") && h.contains("Screener") && h.contains("Records"));
    let (_, f) = get(&app, "/empty/facts?view=needs-answer").await;
    assert!(
        f.contains("Getting your mail \u{b7} 1,240 messages so far"),
        "{f}"
    );
    assert!(!f.contains("Inbox zero") && !f.contains("caught up"), "{f}");
}

#[tokio::test]
async fn first_run_without_stored_mail() {
    let (app, state) = ctx();
    backfill(&state, Some(r#"{"done":false,"stored":0}"#));
    let (_, h) = get(&app, "/containers/screener").await;
    assert!(
        h.contains("Getting your mail") && !h.contains("No new senders"),
        "{h}"
    );
}

#[tokio::test]
async fn done_or_absent_key_behaves_as_before() {
    let (app, state) = ctx();
    for v in [None, Some(r#"{"done":true,"stored":50}"#)] {
        backfill(&state, v);
        let (_, h) = get(&app, "/containers/needs-answer").await;
        assert!(
            h.contains("caught up") && !h.contains("Getting your mail"),
            "{h}"
        );
        let (_, f) = get(&app, "/empty/facts?view=needs-answer").await;
        assert!(f.contains("Inbox zero"), "{f}");
    }
}

#[tokio::test]
async fn tick_records_nothing_while_syncing() {
    let (app, state) = ctx();
    backfill(&state, Some(r#"{"done":false,"stored":10}"#));
    let out = post_tick(&app).await;
    assert!(out.contains(r#""on":false"#), "{out}");
    let rows: i64 = state
        .db
        .with_conn(|c| Ok(c.query_row("SELECT COUNT(*) FROM zero_days", [], |r| r.get(0))?))
        .unwrap();
    assert_eq!(rows, 0);
    backfill(&state, None);
    assert!(post_tick(&app).await.contains(r#""on":true"#));
}

#[tokio::test]
async fn search_and_filter_empties_keep_their_copy() {
    let (app, state) = ctx();
    backfill(&state, Some(r#"{"done":false,"stored":10}"#));
    let (_, h) = get(&app, "/containers/feed?f=unread").await;
    assert!(
        h.contains("Clear filters") && !h.contains("Getting your mail"),
        "{h}"
    );
}
