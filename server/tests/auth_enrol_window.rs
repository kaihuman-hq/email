//! Break-glass window (A9 / D12): 15 min from process start. Own test binary, because the
//! window start is process-wide (first set wins): here it started 16 min ago.

mod common;
use common::router;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::{self, Db, auth};
use email_server::sender::SenderRegistry;
use email_server::web::{AppState, auth_routes};
use http_body_util::BodyExt;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

fn state() -> AppState {
    let cfg = "[server]\nauth_token_env = \"EMAIL_TEST_A9_TOKEN_NEVER_SET\"\nenrol_secret_env = \"PATH\"\nbase_url = \"http://localhost:8080\"\n[gmail]\nusername = \"me@gmail.com\"\n";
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

#[tokio::test]
async fn closed_after_15_minutes() {
    auth_routes::start_enrol_window(Instant::now() - Duration::from_secs(16 * 60));
    let st = state();
    let app = router(st.clone());
    let before = st
        .db
        .with_conn(|c| auth::list_sessions(c, db::now_unix()))
        .unwrap()
        .len();

    let res = app
        .clone()
        .oneshot(Request::get("/auth/enrol").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let b = res.into_body().collect().await.unwrap().to_bytes();
    let b = String::from_utf8_lossy(&b);
    assert!(!b.contains(r#"name="secret""#), "{b}");
    assert!(b.contains("closed"), "{b}");

    let secret: String = std::env::var("PATH")
        .unwrap()
        .bytes()
        .map(|b| format!("%{b:02X}"))
        .collect();
    let res = app
        .clone()
        .oneshot(
            Request::post("/auth/enrol")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!("secret={secret}")))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    assert!(res.headers().get(header::SET_COOKIE).is_none());
    let after = st
        .db
        .with_conn(|c| auth::list_sessions(c, db::now_unix()))
        .unwrap()
        .len();
    assert_eq!(after, before, "sessions untouched");
}
