//! Password setting (round 3, A5): `POST /auth/password` needs a full session inside its
//! step-up window, or an enrol session; argon2id PHC string lands in `auth_kv`.

mod common;
use common::router;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::{self, Db, auth};
use email_server::sender::SenderRegistry;
use email_server::web::{AppState, session};
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

fn state() -> AppState {
    let cfg = "[server]\nauth_token_env = \"PATH\"\nbase_url = \"http://127.0.0.1:8080\"\n[gmail]\nusername = \"me@gmail.com\"\n";
    let cfg = Arc::new(Config::from_toml_str(cfg).unwrap());
    let (ui_tx, _) = broadcast::channel(8);
    let (imap_tx, _rx) = mpsc::channel(8);
    AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    }
}

async fn post(app: &Router, cookie: &str, body: &str) -> (StatusCode, HeaderMap) {
    let mut b = Request::post("/auth/password")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    if !cookie.is_empty() {
        b = b.header(header::COOKIE, cookie);
    }
    let res = app
        .clone()
        .oneshot(b.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    (res.status(), res.headers().clone())
}

fn stored(st: &AppState) -> Option<String> {
    st.db
        .with_conn(|c| auth::kv_get(c, "password_hash"))
        .unwrap()
}

const PW: &str = "password=correct+horse+battery&confirm=correct+horse+battery";

#[tokio::test]
async fn sets_password_inside_stepup_window() {
    let st = state();
    let app = router(st.clone());
    let c = common::fresh_session_cookie(&st);
    let (s, h) = post(&app, &c, PW).await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert_eq!(h[header::LOCATION], "/security?ok=password");
    let phc = stored(&st).expect("hash stored");
    assert!(phc.starts_with("$argon2id$"));
    assert!(email_server::auth::password::verify("correct horse battery".into(), phc).await);
}

#[tokio::test]
async fn refused_without_stepup() {
    let st = state();
    let app = router(st.clone());
    let c = common::fresh_session_cookie(&st);
    let h = session::hash_id(c.split_once('=').unwrap().1);
    st.db
        .with_conn(|conn| {
            auth::set_stepup(conn, &h, db::now_unix() - 1)?;
            Ok(())
        })
        .unwrap();
    let (s, hd) = post(&app, &c, PW).await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert_eq!(hd[header::LOCATION], "/security?err=stepup");
    assert_eq!(stored(&st), None);
}

#[tokio::test]
async fn refused_without_session() {
    let st = state();
    let app = router(st.clone());
    let (s, h) = post(&app, "", PW).await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert_eq!(h[header::LOCATION], "/login");
    assert_eq!(stored(&st), None);
}

#[tokio::test]
async fn short_and_mismatch_refused() {
    let st = state();
    let app = router(st.clone());
    let c = common::fresh_session_cookie(&st);
    let (_, h) = post(&app, &c, "password=short&confirm=short").await;
    assert_eq!(h[header::LOCATION], "/security?err=short");
    let (_, h) = post(
        &app,
        &c,
        "password=correct+horse+battery&confirm=correct+horse+batterY",
    )
    .await;
    assert_eq!(h[header::LOCATION], "/security?err=mismatch");
    assert_eq!(stored(&st), None);
}

#[tokio::test]
async fn enrol_session_may_set_password() {
    let st = state();
    let app = router(st.clone());
    let raw = st
        .db
        .with_conn(|c| session::create(c, "enrol", "enrol", db::now_unix()))
        .unwrap();
    // An enrol session needs no step-up window.
    st.db
        .with_conn(|c| {
            auth::set_stepup(c, &session::hash_id(&raw), 0)?;
            Ok(())
        })
        .unwrap();
    let (s, h) = post(&app, &format!("mail_session={raw}"), PW).await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert_eq!(h[header::LOCATION], "/auth/enrol?ok=password");
    assert!(stored(&st).is_some());
}
