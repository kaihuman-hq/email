//! Prefs API and Settings page (v20 WP-E). In-memory DB.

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

fn post(body: &str) -> Request<Body> {
    Request::post("/settings")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

#[tokio::test]
async fn prefs_defaults_round_trip_and_validation() {
    let a = app();
    let (st, b) = call(
        &a,
        Request::get("/prefs.json").body(Body::empty()).unwrap(),
        true,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let v: serde_json::Value = serde_json::from_str(&b).unwrap();
    assert_eq!(
        (
            v["advance"].as_str(),
            v["zoom"].as_str(),
            v["keys"].as_str()
        ),
        (Some("next"), Some("auto"), Some("on"))
    );
    let (st, b) = call(&a, post(r#"{"zoom":"1.15","nope":1}"#), true).await;
    assert_eq!(st, StatusCode::OK, "{b}");
    let (_, b) = call(
        &a,
        Request::get("/prefs.json").body(Body::empty()).unwrap(),
        true,
    )
    .await;
    assert!(b.contains(r#""zoom":"1.15""#), "{b}");
    let (st, _) = call(&a, post(r#"{"keys":"maybe"}"#), true).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (_, b) = call(
        &a,
        Request::get("/prefs.json").body(Body::empty()).unwrap(),
        true,
    )
    .await;
    assert!(b.contains(r#""keys":"on""#), "{b}");
}

#[tokio::test]
async fn prefs_need_a_session_and_the_origin_guard() {
    let a = app();
    let (st, _) = call(
        &a,
        Request::get("/prefs.json").body(Body::empty()).unwrap(),
        false,
    )
    .await;
    assert_ne!(st, StatusCode::OK);
    let (st, _) = call(&a, post(r#"{"zoom":"1"}"#), false).await;
    assert_ne!(st, StatusCode::OK);
    // Cross-site POST is refused by the request guard, session or not.
    let mut r = post(r#"{"zoom":"1"}"#);
    r.headers_mut()
        .insert("sec-fetch-site", "cross-site".parse().unwrap());
    let (st, _) = call(&a, r, true).await;
    assert_eq!(st, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn settings_page_shows_current_values() {
    let a = app();
    call(&a, post(r#"{"zoom":"1.34","advance":"list"}"#), true).await;
    let (st, b) = call(
        &a,
        Request::get("/settings").body(Body::empty()).unwrap(),
        true,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(b.contains(r#"<option value="1.34" selected>"#), "{b}");
    assert!(b.contains(r#"<option value="list" selected>"#), "{b}");
    assert!(b.contains(r#"<option value="on" selected>"#), "{b}"); // keys default
    // CSP `script-src 'self'` blocks inline handlers (v23 C7).
    for h in [" onsubmit=", " onclick=", " onchange=", " oninput="] {
        assert!(!b.contains(h), "inline handler {h}");
    }
}

#[tokio::test]
async fn key_remap_is_validated_stored_and_shown() {
    let a = app();
    // Rejected: chord prefix, a key another action uses; nothing is saved.
    for bad in [r#"{"keymap":{"done":"g"}}"#, r#"{"keymap":{"done":"r"}}"#] {
        let (st, b) = call(&a, post(bad), true).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{b}");
        assert!(b.contains("class=\"error\""), "{b}");
    }
    let get = || Request::get("/prefs.json").body(Body::empty()).unwrap();
    let (_, b) = call(&a, get(), true).await;
    assert!(b.contains(r#""keymap":{}"#), "{b}");
    let (st, b) = call(&a, post(r#"{"keymap":{"done":"d"}}"#), true).await;
    assert_eq!(st, StatusCode::OK, "{b}");
    let (_, b) = call(&a, get(), true).await;
    assert!(b.contains(r#""keymap":{"done":"d"}"#), "{b}");
    let (_, page) = call(
        &a,
        Request::get("/settings").body(Body::empty()).unwrap(),
        true,
    )
    .await;
    assert!(
        page.contains("Reset keys") && page.contains("data-key-id=\"done\""),
        "{page}"
    );
    assert!(page.contains(r#"value="d""#), "{page}");
    // Reset: an empty object.
    call(&a, post(r#"{"keymap":{}}"#), true).await;
    let (_, b) = call(&a, get(), true).await;
    assert!(b.contains(r#""keymap":{}"#), "{b}");
}

#[tokio::test]
async fn shell_help_shows_remapped_calendar_keys_to_the_signed_in_user_only() {
    let a = app();
    let (st, _) = call(&a, post(r#"{"keymap":{"calendar:t":"x"}}"#), true).await;
    assert_eq!(st, StatusCode::OK);
    // The shell needs the built web app (`web/dist`); CI without it checks the rest.
    if email_server::web::Assets::get("index.html").is_some() {
        let get = || Request::get("/").body(Body::empty()).unwrap();
        let (_, authed) = call(&a, get(), true).await;
        assert!(
            authed.contains("<dt><kbd>x</kbd></dt><dd>Today</dd>"),
            "calendar help follows the remap"
        );
        // `/` is public: without a session the shell shows the defaults (no state oracle).
        let (_, anon) = call(&a, get(), false).await;
        assert!(anon.contains("<dt><kbd>t</kbd></dt><dd>Today</dd>"));
    }
    // Settings: the new namespaces carry a context tag.
    let (_, page) = call(
        &a,
        Request::get("/settings").body(Body::empty()).unwrap(),
        true,
    )
    .await;
    for tag in [
        "(reading a thread)",
        "(sender categories)",
        "(calendar dialogs)",
    ] {
        assert!(page.contains(tag), "{tag}");
    }
}

#[tokio::test]
async fn shell_is_private_and_varies_by_cookie() {
    let a = app();
    let req = Request::get("/")
        .header(header::COOKIE, cookie())
        .body(Body::empty())
        .unwrap();
    let res = a.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()[header::CACHE_CONTROL], "no-store");
    let vary: Vec<_> = res.headers().get_all(header::VARY).iter().collect();
    assert!(vary.iter().any(|v| v.to_str().unwrap().contains("Cookie")));
}
