//! Inbox-zero game: `POST /zero/tick`, `GET /zero`, `POST /zero/pref`.

mod common;
use common::router;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db, now_unix, zero};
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

fn add(state: &AppState, id: i64, c: Container) {
    state
        .db
        .with_conn(|conn| {
            let m = NewMessage {
                gm_msgid: id,
                gm_thrid: id,
                imap_uid: id as u32,
                message_id_header: format!("<m{id}@x>"),
                from_addr: format!("s{id}@x.com"),
                subject: format!("s {id}"),
                received_at: 1_700_000_000 + id,
                ..Default::default()
            };
            upsert_message(conn, &m, c)?;
            Ok(())
        })
        .unwrap();
}

async fn call(app: &Router, method: &str, uri: &str, body: &str) -> (StatusCode, String) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::COOKIE, common::cookie())
        .header("hx-request", "true")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(body.to_owned()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let st = res.status();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (st, String::from_utf8_lossy(&b).into_owned())
}

fn today() -> String {
    zero::day_str(zero::utc_day(now_unix()))
}

#[tokio::test]
async fn tick_counts_then_celebrates_once() {
    let (app, state) = ctx();
    add(&state, 1, Container::NeedsAnswer);
    add(&state, 2, Container::Screener);
    add(&state, 3, Container::Feed); // does not count
    let body = format!("day={}", today());
    let (st, j) = call(&app, "POST", "/zero/tick", &body).await;
    assert_eq!(st, StatusCode::OK, "{j}");
    let v: serde_json::Value = serde_json::from_str(&j).unwrap();
    assert_eq!(
        (v["open"].as_i64(), v["zero"].as_bool()),
        (Some(2), Some(false))
    );
    assert_eq!(v["first_today"], false);

    state
        .db
        .with_conn(|c| {
            c.execute(
                "UPDATE threads SET container = 'done' WHERE gm_thrid IN (1, 2)",
                [],
            )?;
            Ok(())
        })
        .unwrap();
    let (_, j) = call(&app, "POST", "/zero/tick", &body).await;
    let v: serde_json::Value = serde_json::from_str(&j).unwrap();
    assert_eq!(
        (v["zero"].as_bool(), v["first_today"].as_bool()),
        (Some(true), Some(true))
    );
    assert_eq!(
        (v["peak"].as_i64(), v["streak"].as_i64()),
        (Some(2), Some(1))
    );
    let (_, j) = call(&app, "POST", "/zero/tick", &body).await;
    let v: serde_json::Value = serde_json::from_str(&j).unwrap();
    assert_eq!(v["first_today"], false);
    assert_eq!(v["zero"], true);
}

#[tokio::test]
async fn bad_day_is_refused() {
    let (app, _) = ctx();
    for d in ["2020-01-01", "tomorrow", "2999-01-01"] {
        let (st, _) = call(&app, "POST", "/zero/tick", &format!("day={d}")).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{d}");
    }
}

#[tokio::test]
async fn page_shows_streak_and_grid_and_pref_turns_it_off() {
    let (app, state) = ctx();
    state
        .db
        .with_conn(|c| {
            zero::record(c, &today(), 0, 1)?;
            Ok(())
        })
        .unwrap();
    let (st, h) = call(&app, "GET", "/zero", "").await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        h.contains("zero-streak") && h.contains("day 1") || h.contains(">1<"),
        "{h}"
    );
    assert_eq!(h.matches("data-cell=").count(), 84, "12 weeks");
    assert!(h.contains(r#"data-cell="zero""#));

    let (st, _) = call(&app, "POST", "/zero/pref", "on=0").await;
    assert_eq!(st, StatusCode::OK);
    let (_, j) = call(&app, "POST", "/zero/tick", &format!("day={}", today())).await;
    let v: serde_json::Value = serde_json::from_str(&j).unwrap();
    assert_eq!(v["on"], false);
    let visits = state
        .db
        .with_conn(|c| Ok(c.query_row("SELECT visits FROM zero_days", [], |r| r.get::<_, i64>(0))?))
        .unwrap();
    assert_eq!(visits, 1, "off: nothing recorded");
    let (_, h) = call(&app, "GET", "/zero", "").await;
    assert!(h.contains("is off"), "{h}");
    let (_, f) = call(&app, "GET", "/empty/facts?view=done", "").await;
    assert!(!f.contains("zero-now"));
}

#[tokio::test]
async fn empty_facts_show_the_streak() {
    let (app, state) = ctx();
    state
        .db
        .with_conn(|c| {
            zero::record(c, "2026-11-01", 0, 1)?;
            zero::record(c, "2026-11-02", 0, 1)?;
            Ok(())
        })
        .unwrap();
    let (_, f) = call(&app, "GET", "/empty/facts?view=done", "").await;
    assert!(f.contains("zero-now") && f.contains("day 2"), "{f}");
}
