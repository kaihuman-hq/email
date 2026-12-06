//! Proxy secret check (round 3, D9): `X-Proxy-Auth` before the fetch-metadata guard.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use email_server::config::Config;
use email_server::db::Db;
use email_server::sender::SenderRegistry;
use email_server::web::{AppState, router_with_proxy_secret};
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

fn state() -> AppState {
    let cfg = "[gmail]\nusername = \"me@gmail.com\"\n";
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

async fn status(secret: Option<&str>, path: &str, hdr: Option<&str>) -> StatusCode {
    let mut b = Request::builder().uri(path);
    if let Some(h) = hdr {
        b = b.header("x-proxy-auth", h);
    }
    router_with_proxy_secret(state(), secret.map(String::from))
        .oneshot(b.body(Body::empty()).unwrap())
        .await
        .unwrap()
        .status()
}

#[tokio::test]
async fn unset_or_empty_is_open() {
    assert_eq!(status(None, "/healthz", None).await, StatusCode::OK);
    assert_ne!(status(None, "/login", None).await, StatusCode::NOT_FOUND);
    assert_ne!(
        status(Some(""), "/login", None).await,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn missing_or_wrong_is_404() {
    assert_eq!(
        status(Some("s3"), "/login", None).await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        status(Some("s3"), "/login", Some("s4")).await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        status(Some("s3"), "/login", Some("s3x")).await,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn denied_body_is_empty() {
    use http_body_util::BodyExt;
    let res = router_with_proxy_secret(state(), Some("s3".into()))
        .oneshot(
            Request::builder()
                .uri("/login")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    let body = res.into_body().collect().await.unwrap().to_bytes();
    assert!(body.is_empty());
}

#[tokio::test]
async fn secret_is_trimmed() {
    assert_ne!(
        status(Some(" s3\n"), "/login", Some("s3")).await,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn correct_passes_and_healthz_always() {
    assert_ne!(
        status(Some("s3"), "/login", Some("s3")).await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(status(Some("s3"), "/healthz", None).await, StatusCode::OK);
}
