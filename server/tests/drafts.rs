//! Drafts API (v22 WP-C): round trip, 409 for an older write, caps, auth, delete.

mod common;
use common::{cookie, router};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::Db;
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use http_body_util::BodyExt;
use serde_json::Value;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

const CFG: &str = r#"
[server]
auth_token_env = "PATH"
[gmail]
username = "me@gmail.com"
"#;

fn app() -> Router {
    let cfg = Arc::new(Config::from_toml_str(CFG).unwrap());
    let (ui_tx, _) = broadcast::channel(64);
    let (imap_tx, rx) = mpsc::channel(64);
    std::mem::forget(rx);
    router(AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    })
}

async fn call(app: &Router, mut req: Request<Body>, authed: bool) -> (StatusCode, String) {
    if authed {
        req.headers_mut()
            .insert(header::COOKIE, cookie().parse().unwrap());
    }
    let res = app.clone().oneshot(req).await.unwrap();
    let st = res.status();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (st, String::from_utf8_lossy(&b).into_owned())
}

fn put(key: &str, body: &str, at: i64) -> Request<Body> {
    let j = serde_json::json!({"body": body, "fields": {"to": "a@x.example", "subject": "Hi"}, "updated_at": at});
    Request::put(format!("/drafts/{key}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(j.to_string()))
        .unwrap()
}
fn get(key: &str) -> Request<Body> {
    Request::get(format!("/drafts/{key}"))
        .body(Body::empty())
        .unwrap()
}
fn del(key: &str) -> Request<Body> {
    Request::delete(format!("/drafts/{key}"))
        .body(Body::empty())
        .unwrap()
}

#[tokio::test]
async fn round_trip_conflict_and_delete() {
    let a = app();
    assert_eq!(call(&a, get("42"), true).await.0, StatusCode::NO_CONTENT);
    assert_eq!(
        call(&a, put("42", "Hello", 2000), true).await.0,
        StatusCode::NO_CONTENT
    );
    let (st, b) = call(&a, get("42"), true).await;
    assert_eq!(st, StatusCode::OK);
    let v: Value = serde_json::from_str(&b).unwrap();
    assert_eq!(v["body"], "Hello");
    assert_eq!(v["fields"]["to"], "a@x.example");
    assert_eq!(v["updated_at"], 2000);

    // An older write does not overwrite; the stored copy comes back with 409.
    let (st, b) = call(&a, put("42", "stale", 1000), true).await;
    assert_eq!(st, StatusCode::CONFLICT);
    let v: Value = serde_json::from_str(&b).unwrap();
    assert_eq!(v["body"], "Hello");
    let (_, b) = call(&a, get("42"), true).await;
    assert!(b.contains("Hello"));

    // Newer wins; resend slots have their own key.
    assert_eq!(
        call(&a, put("42", "Newer", 3000), true).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        call(&a, put("resend:ob1", "R", 1), true).await.0,
        StatusCode::NO_CONTENT
    );
    assert!(call(&a, get("42"), true).await.1.contains("Newer"));

    assert_eq!(call(&a, del("42"), true).await.0, StatusCode::NO_CONTENT);
    assert_eq!(call(&a, get("42"), true).await.0, StatusCode::NO_CONTENT);
    assert_eq!(call(&a, get("resend:ob1"), true).await.0, StatusCode::OK);
}

#[tokio::test]
async fn caps_and_bad_input() {
    let a = app();
    let big = "x".repeat(256 * 1024);
    assert_eq!(
        call(&a, put("new", &big, 1), true).await.0,
        StatusCode::PAYLOAD_TOO_LARGE
    );
    assert_eq!(
        call(&a, put("a.b", "x", 1), true).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(call(&a, get("new"), true).await.0, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn needs_login_and_same_origin() {
    let a = app();
    for req in [get("new"), put("new", "x", 1), del("new")] {
        let st = call(&a, req, false).await.0;
        assert!(
            st == StatusCode::UNAUTHORIZED || st.is_redirection(),
            "{st}"
        );
    }
    let mut req = put("new", "x", 1);
    req.headers_mut()
        .insert("sec-fetch-site", "cross-site".parse().unwrap());
    assert_eq!(call(&a, req, true).await.0, StatusCode::FORBIDDEN);
    assert_eq!(call(&a, get("new"), true).await.0, StatusCode::NO_CONTENT);
}
