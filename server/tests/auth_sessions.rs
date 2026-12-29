//! Server-side sessions (round 3, A2) and the token-login gate (A3): expiry, rotation,
//! logout, revoke-all, cookie names per `base_url`, legacy cookie handling, throttle.

mod common;
use common::router;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::Db;
use email_server::db::auth;
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use email_server::web::session;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

// `PATH` is always set, so it serves as the token env var without unsafe `set_var`.
fn token() -> String {
    std::env::var("PATH").unwrap()
}

fn state(base: &str) -> AppState {
    let cfg = format!(
        "[server]\nauth_token_env = \"PATH\"\nbase_url = \"{base}\"\n[gmail]\nusername = \"me@gmail.com\"\n"
    );
    let cfg = Arc::new(Config::from_toml_str(&cfg).unwrap());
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

const LOCAL: &str = "http://127.0.0.1:8080";
const PUBLIC: &str = "https://mail.test";

async fn send(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap) {
    let res = app.clone().oneshot(req).await.unwrap();
    (res.status(), res.headers().clone())
}

async fn get_with(app: &Router, uri: &str, cookie: &str) -> (StatusCode, HeaderMap) {
    let mut b = Request::get(uri).header("hx-request", "true");
    if !cookie.is_empty() {
        b = b.header(header::COOKIE, cookie);
    }
    send(app, b.body(Body::empty()).unwrap()).await
}

fn post_with(uri: &str, cookie: &str, body: &str) -> Request<Body> {
    let mut b =
        Request::post(uri).header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    if !cookie.is_empty() {
        b = b.header(header::COOKIE, cookie);
    }
    b.body(Body::from(body.to_string())).unwrap()
}

fn urlenc(s: &str) -> String {
    s.bytes().map(|b| format!("%{b:02X}")).collect()
}

/// `name=value` of the session cookie a response sets.
fn set_session(h: &HeaderMap) -> Option<String> {
    h.get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|v| v.contains("mail_session=") && !v.contains("Max-Age=0"))
        .map(|v| v.split(';').next().unwrap().to_string())
}

fn set_cookies(h: &HeaderMap) -> Vec<String> {
    h.get_all(header::SET_COOKIE)
        .iter()
        .map(|v| v.to_str().unwrap().to_string())
        .collect()
}

fn id_hash(cookie: &str) -> String {
    session::hash_id(cookie.split_once('=').unwrap().1)
}

fn sql(st: &AppState, q: &str, h: &str) {
    st.db
        .with_conn(|c| {
            c.execute(q, [h])?;
            Ok(())
        })
        .unwrap();
}

async fn login(app: &Router, cookie: &str) -> (StatusCode, HeaderMap) {
    send(
        app,
        post_with("/login", cookie, &format!("token={}", urlenc(&token()))),
    )
    .await
}

#[tokio::test]
async fn idle_expiry() {
    let st = state(LOCAL);
    let app = router(st.clone());
    let c = common::session_cookie(&st);
    assert_eq!(get_with(&app, "/sidebar", &c).await.0, StatusCode::OK);
    sql(
        &st,
        "UPDATE sessions SET last_seen = last_seen - 7 * 86400 - 1 WHERE id_hash = ?1",
        &id_hash(&c),
    );
    assert_eq!(
        get_with(&app, "/sidebar", &c).await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn absolute_expiry() {
    let st = state(LOCAL);
    let app = router(st.clone());
    let c = common::session_cookie(&st);
    sql(
        &st,
        "UPDATE sessions SET expires = strftime('%s','now') - 1 WHERE id_hash = ?1",
        &id_hash(&c),
    );
    assert_eq!(
        get_with(&app, "/sidebar", &c).await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn login_makes_a_new_id_and_kills_the_old_one() {
    let st = state(LOCAL);
    let app = router(st.clone());
    let old = common::session_cookie(&st);
    let (s, h) = login(&app, &old).await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let new = set_session(&h).expect("session cookie set");
    assert_ne!(new, old);
    assert_eq!(new.len(), "mail_session=".len() + 64);
    assert_eq!(get_with(&app, "/sidebar", &new).await.0, StatusCode::OK);
    assert_eq!(
        get_with(&app, "/sidebar", &old).await.0,
        StatusCode::UNAUTHORIZED
    );
    // Stored: hash only, full scope, step-up window of 10 min.
    let row = st
        .db
        .with_conn(|c| auth::get_session(c, &id_hash(&new), email_server::db::now_unix()))
        .unwrap()
        .unwrap();
    assert_eq!(row.scope, "full");
    assert!((row.stepup_until - row.created - 600).abs() <= 1);
    assert!((row.expires - row.created - 30 * 86400).abs() <= 1);
}

#[tokio::test]
async fn logout_kills_a_copied_cookie() {
    let st = state(LOCAL);
    let app = router(st.clone());
    let c = common::session_cookie(&st);
    let copy = c.clone();
    let (s, h) = send(&app, post_with("/logout", &c, "")).await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert_eq!(h[header::LOCATION], "/login");
    // Offline copies (mail, queued actions, local outbox) leave the device with the session.
    assert_eq!(h["clear-site-data"], r#""cache", "storage""#);
    assert!(
        set_cookies(&h)
            .iter()
            .any(|v| v.starts_with("mail_session=;") && v.contains("Max-Age=0")),
        "{:?}",
        set_cookies(&h)
    );
    assert_eq!(
        get_with(&app, "/sidebar", &copy).await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn revoke_all_ends_every_session() {
    let st = state(LOCAL);
    let app = router(st.clone());
    let a = common::session_cookie(&st);
    let b = common::fresh_session_cookie(&st);
    assert_ne!(a, b);
    assert_eq!(get_with(&app, "/sidebar", &b).await.0, StatusCode::OK);
    let (s, h) = send(&app, post_with("/sessions/revoke-all", &a, "")).await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert_eq!(h[header::LOCATION], "/login");
    assert_eq!(h["clear-site-data"], r#""cache", "storage""#);
    for c in [&a, &b] {
        assert_eq!(
            get_with(&app, "/sidebar", c).await.0,
            StatusCode::UNAUTHORIZED
        );
    }
}

#[tokio::test]
async fn old_hex_token_cookie_is_rejected() {
    let st = state(LOCAL);
    let app = router(st.clone());
    let hex: String = token().bytes().map(|b| format!("{b:02x}")).collect();
    assert_eq!(
        get_with(&app, "/sidebar", &format!("mail_session={hex}"))
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn cookie_name_and_attributes_per_base_url() {
    for (base, name, secure) in [
        (LOCAL, "mail_session=", false),
        ("http://localhost:3000", "mail_session=", false),
        ("http://[::1]:8080", "mail_session=", false),
        (PUBLIC, "__Host-mail_session=", true),
        ("http://mail.lan", "__Host-mail_session=", true),
    ] {
        let st = state(base);
        let app = router(st);
        let (s, h) = login(&app, "").await;
        assert_eq!(s, StatusCode::SEE_OTHER, "{base}");
        let set = set_cookies(&h);
        let v = set.iter().find(|v| v.starts_with(name)).expect(base);
        for attr in ["HttpOnly", "SameSite=Lax", "Path=/", "Max-Age=2592000"] {
            assert!(v.contains(attr), "{base}: {v}");
        }
        assert_eq!(v.contains("Secure"), secure, "{base}: {v}");
        let cookie = v.split(';').next().unwrap();
        assert_eq!(get_with(&app, "/sidebar", cookie).await.0, StatusCode::OK);
    }
    // The plain name does not authenticate on a public config.
    let st = state(PUBLIC);
    let app = router(st.clone());
    let c = common::session_cookie(&st);
    assert!(c.starts_with("__Host-mail_session="));
    let plain = c.trim_start_matches("__Host-");
    assert_eq!(
        get_with(&app, "/sidebar", plain).await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn legacy_cookie_is_cleared_on_https_config() {
    let st = state(PUBLIC);
    let app = router(st.clone());
    let c = common::session_cookie(&st);
    let (s, h) = get_with(&app, "/sidebar", &format!("mail_session=abc; {c}")).await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        set_cookies(&h)
            .iter()
            .any(|v| v.starts_with("mail_session=;") && v.contains("Max-Age=0")),
        "{:?}",
        set_cookies(&h)
    );
    // Public pages too.
    let (_, h) = get_with(&app, "/login", "mail_session=abc").await;
    assert!(
        set_cookies(&h)
            .iter()
            .any(|v| v.starts_with("mail_session=;")),
    );
    // Not on loopback http, where it is the live name.
    let st = state(LOCAL);
    let app = router(st.clone());
    let c = common::session_cookie(&st);
    let (_, h) = get_with(&app, "/sidebar", &c).await;
    assert!(set_cookies(&h).is_empty(), "{:?}", set_cookies(&h));
}

#[tokio::test]
async fn token_login_is_gated_to_one_per_second() {
    let st = state(LOCAL);
    let app = router(st.clone());
    let mut tasks = Vec::new();
    for _ in 0..20 {
        let app = app.clone();
        tasks.push(tokio::spawn(async move {
            send(&app, post_with("/login", "", "token=wrong")).await.0
        }));
    }
    let mut verified = 0;
    for t in tasks {
        match t.await.unwrap() {
            StatusCode::UNAUTHORIZED => verified += 1,
            StatusCode::TOO_MANY_REQUESTS => {}
            s => panic!("unexpected {s}"),
        }
    }
    assert!(verified <= 1, "{verified} verified");
    // Within the same second a correct token is refused unverified, too.
    assert_eq!(login(&app, "").await.0, StatusCode::TOO_MANY_REQUESTS);
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let (s, h) = login(&app, "").await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert!(set_session(&h).is_some());
}
