//! `/api/v1/meta` says `demo: true` only for the mock router (own binary: the flag is
//! process-wide).

use std::sync::Arc;

use axum::body::Body;
use axum::http::Request;
use email_server::config::Config;
use email_server::db::Db;
use email_server::sender::SenderRegistry;
use email_server::web::{AppState, mock};
use http_body_util::BodyExt;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

#[tokio::test]
async fn meta_is_demo_in_mock_mode_and_home_needs_no_token() {
    let toml = "[server]\nauth_token_env = \"PATH\"\n[gmail]\nusername = \"me@gmail.com\"\n";
    let cfg = Arc::new(Config::from_toml_str(toml).unwrap());
    let (ui_tx, _) = broadcast::channel(8);
    let (imap_tx, imap_rx) = mpsc::channel(8);
    std::mem::forget(imap_rx);
    let state = AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    };
    let app = mock::router(state);
    let res = app
        .clone()
        .oneshot(Request::get("/api/v1/meta").body(Body::empty()).unwrap())
        .await
        .unwrap();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    let v: serde_json::Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(v["demo"], true);
    let res = app
        .oneshot(Request::get("/api/v1/home").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
}
