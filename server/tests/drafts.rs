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
        StatusCode::OK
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
        StatusCode::OK
    );
    assert_eq!(
        call(&a, put("resend:ob1", "R", 1), true).await.0,
        StatusCode::OK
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

fn put_rev(key: &str, body: &str, rev: i64, atts: &str) -> Request<Body> {
    let j =
        serde_json::json!({"body": body, "fields": {"atts": atts}, "updated_at": 1, "rev": rev});
    Request::put(format!("/drafts/{key}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(j.to_string()))
        .unwrap()
}

/// fix WP-2: two devices on the same rev; the second write gets 409 with the first one's copy,
/// then wins when based on the rev it was shown. Uploads named in `atts` come back on GET.
#[tokio::test]
async fn rev_conflict_and_held_files() {
    let a = app();
    let up = Request::post("/uploads?name=plan.pdf")
        .header(header::CONTENT_TYPE, "application/pdf")
        .body(Body::from("PDF"))
        .unwrap();
    let (st, b) = call(&a, up, true).await;
    assert_eq!(st, StatusCode::OK, "{b}");
    let id = serde_json::from_str::<Value>(&b).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    let (st, b) = call(&a, put_rev("9", "A1", 0, &id), true).await;
    assert_eq!((st, b.as_str()), (StatusCode::OK, r#"{"rev":1}"#));
    // Device B (based on rev 1) saves; device A (also on rev 1) is told.
    assert_eq!(
        call(&a, put_rev("9", "B", 1, &id), true).await.0,
        StatusCode::OK
    );
    let (st, b) = call(&a, put_rev("9", "A2", 1, &id), true).await;
    assert_eq!(st, StatusCode::CONFLICT);
    let v: Value = serde_json::from_str(&b).unwrap();
    assert_eq!(
        (v["body"].as_str(), v["rev"].as_i64()),
        (Some("B"), Some(2))
    );
    // "Keep mine".
    let (st, b) = call(&a, put_rev("9", "A2", 2, &id), true).await;
    assert_eq!((st, b.as_str()), (StatusCode::OK, r#"{"rev":3}"#));

    let v: Value = serde_json::from_str(&call(&a, get("9"), true).await.1).unwrap();
    assert_eq!(v["rev"], 3);
    assert_eq!(v["atts"][0]["id"], id.as_str());
    assert_eq!(v["atts"][0]["name"], "plan.pdf");
    assert_eq!(v["atts"][0]["size"], 3);

    // Discard: the held upload goes too.
    assert_eq!(call(&a, del("9"), true).await.0, StatusCode::NO_CONTENT);
    let gone = Request::delete(format!("/uploads/{id}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(call(&a, gone, true).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn list_shows_new_message_drafts_only() {
    let a = app();
    assert_eq!(
        call(
            &a,
            Request::get("/drafts").body(Body::empty()).unwrap(),
            true
        )
        .await,
        (StatusCode::OK, "[]".to_string())
    );
    for (k, at) in [("new", 1), ("new:77", 3), ("12345", 2)] {
        assert_eq!(call(&a, put(k, "text", at), true).await.0, StatusCode::OK);
    }
    // An empty draft is not listed.
    let empty = serde_json::json!({"body": "", "fields": {}, "updated_at": 9});
    let r = Request::put("/drafts/new:5")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(empty.to_string()))
        .unwrap();
    assert_eq!(call(&a, r, true).await.0, StatusCode::OK);
    let (st, body) = call(
        &a,
        Request::get("/drafts").body(Body::empty()).unwrap(),
        true,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let v: Value = serde_json::from_str(&body).unwrap();
    let keys: Vec<&str> = v
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["key"].as_str().unwrap())
        .collect();
    assert_eq!(keys, ["new:77", "new"], "newest first: {body}");
    assert_eq!(v[0]["subject"], "Hi");
    assert_eq!(v[0]["to"], "a@x.example");
    assert_eq!(v[0]["origin"], "local");
    assert_eq!(v[0]["updated_at"], 3);
    // Not logged in: refused.
    let (st, _) = call(
        &a,
        Request::get("/drafts").body(Body::empty()).unwrap(),
        false,
    )
    .await;
    assert_ne!(st, StatusCode::OK);
    // A single missing draft is still 204.
    assert_eq!(
        call(&a, get("new:nope"), true).await.0,
        StatusCode::NO_CONTENT
    );
}
