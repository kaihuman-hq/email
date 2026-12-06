//! Break-glass enrolment (round 3, A9 / D12): `AUTH_ENROLL` opens only the enrol page,
//! within 15 min of process start, single use, revoking every session.

mod common;
use common::authn::Soft;
use common::router;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::{self, Db, auth};
use email_server::sender::SenderRegistry;
use email_server::web::{AppState, session};
use http_body_util::BodyExt;
use ring::digest::{SHA256, digest};
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

const LOCAL: &str = "http://localhost:8080";

/// `PATH` is always set, so it stands in for the enrol secret without unsafe `set_var`.
fn secret() -> String {
    std::env::var("PATH").unwrap()
}

fn state_with(enrol_env: &str) -> AppState {
    let cfg = format!(
        "[server]\nauth_token_env = \"EMAIL_TEST_A9_TOKEN_NEVER_SET\"\nenrol_secret_env = \"{enrol_env}\"\nbase_url = \"{LOCAL}\"\n[gmail]\nusername = \"me@gmail.com\"\n"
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

fn state() -> AppState {
    state_with("PATH")
}

async fn send(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, String) {
    let res = app.clone().oneshot(req).await.unwrap();
    let (s, h) = (res.status(), res.headers().clone());
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (s, h, String::from_utf8_lossy(&b).into_owned())
}

async fn get(app: &Router, uri: &str, cookie: &str) -> (StatusCode, HeaderMap, String) {
    let mut b = Request::get(uri);
    if !cookie.is_empty() {
        b = b.header(header::COOKIE, cookie);
    }
    send(app, b.body(Body::empty()).unwrap()).await
}

async fn post_form(
    app: &Router,
    uri: &str,
    cookie: &str,
    body: &str,
) -> (StatusCode, HeaderMap, String) {
    let mut b =
        Request::post(uri).header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    if !cookie.is_empty() {
        b = b.header(header::COOKIE, cookie);
    }
    send(app, b.body(Body::from(body.to_string())).unwrap()).await
}

async fn post_json(app: &Router, uri: &str, cookie: &str, body: &Value) -> (StatusCode, Value) {
    let mut b = Request::post(uri).header(header::CONTENT_TYPE, "application/json");
    if !cookie.is_empty() {
        b = b.header(header::COOKIE, cookie);
    }
    let (s, _, t) = send(app, b.body(Body::from(body.to_string())).unwrap()).await;
    (s, serde_json::from_str(&t).unwrap_or(Value::Null))
}

fn urlenc(s: &str) -> String {
    s.bytes().map(|b| format!("%{b:02X}")).collect()
}

/// Let the next gated enrol attempt through (its own 1 / s gate, `enrol_attempt_at`).
fn open_gate(st: &AppState) {
    st.db
        .with_conn(|c| auth::kv_set(c, "enrol_attempt_at", "0"))
        .unwrap();
}

async fn enrol(app: &Router, st: &AppState, given: &str) -> (StatusCode, HeaderMap, String) {
    open_gate(st);
    post_form(app, "/auth/enrol", "", &format!("secret={}", urlenc(given))).await
}

/// `name=value` of the session cookie a response sets (non-deleting).
fn set_session(h: &HeaderMap) -> Option<String> {
    h.get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|v| v.starts_with("mail_session=") && !v.contains("Max-Age=0"))
        .map(|v| v.to_string())
}

fn sessions(st: &AppState) -> Vec<auth::SessionRow> {
    st.db
        .with_conn(|c| auth::list_sessions(c, db::now_unix()))
        .unwrap()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
fn config_default_env_name() {
    let cfg = Config::from_toml_str("[gmail]\nusername = \"me@gmail.com\"\n").unwrap();
    assert_eq!(cfg.server.enrol_secret_env, "AUTH_ENROLL");
}

#[tokio::test]
async fn page_offers_form_while_open() {
    let app = router(state());
    let (s, _, b) = get(&app, "/auth/enrol", "").await;
    assert_eq!(s, StatusCode::OK);
    assert!(b.contains(r#"action="/auth/enrol""#), "{b}");
    assert!(b.contains(r#"name="secret""#), "{b}");
    assert!(!b.contains(&secret()), "never echoes the value");
}

#[tokio::test]
async fn wrong_secret_refused() {
    let st = state();
    let app = router(st.clone());
    let before = sessions(&st).len();
    let (s, h, b) = enrol(&app, &st, "not-the-secret").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert!(set_session(&h).is_none());
    assert!(b.contains("Enrol failed"), "{b}");
    assert_eq!(sessions(&st).len(), before, "sessions untouched");
    let (s, _, _) = enrol(&app, &st, "").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn attempts_have_a_one_per_second_gate() {
    let st = state();
    let app = router(st.clone());
    assert_eq!(enrol(&app, &st, "wrong").await.0, StatusCode::UNAUTHORIZED);
    // No gate reset: the right secret right after is refused unverified.
    let (s, h, _) = post_form(
        &app,
        "/auth/enrol",
        "",
        &format!("secret={}", urlenc(&secret())),
    )
    .await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS);
    assert!(set_session(&h).is_none());
}

#[tokio::test]
async fn right_secret_revokes_sessions_and_opens_enrol_session() {
    let st = state();
    let app = router(st.clone());
    let full = common::session_cookie(&st);
    let other = common::fresh_session_cookie(&st);
    assert_eq!(sessions(&st).len(), 2);

    let (s, h, _) = enrol(&app, &st, &secret()).await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert_eq!(h[header::LOCATION], "/auth/enrol");
    let set = set_session(&h).expect("enrol session cookie");
    assert!(
        set.contains("Max-Age=900") && set.contains("HttpOnly"),
        "{set}"
    );
    let cookie = set.split(';').next().unwrap().to_string();

    let rows = sessions(&st);
    assert_eq!(rows.len(), 1, "every older session is gone");
    assert_eq!(rows[0].scope, "enrol");
    for old in [&full, &other] {
        let (s, h, _) = get(&app, "/containers/needs_answer", old).await;
        assert_eq!(s, StatusCode::SEE_OTHER, "{old}");
        assert_eq!(h[header::LOCATION], "/login");
    }
    let used = format!(
        "enrol_used:{}",
        hex(digest(&SHA256, secret().as_bytes()).as_ref())
    );
    assert!(
        st.db
            .with_conn(|c| auth::kv_get(c, &used))
            .unwrap()
            .is_some()
    );

    // The enrol page now offers passkey + password + log out.
    let (s, _, b) = get(&app, "/auth/enrol", &cookie).await;
    assert_eq!(s, StatusCode::OK);
    assert!(b.contains(r#"data-auth="register""#), "{b}");
    assert!(b.contains(r#"action="/auth/password""#), "{b}");
    assert!(b.contains(r#"action="/logout""#), "{b}");
    assert!(b.contains("Done, log out"), "{b}");
    assert!(b.contains("/assets/auth.js"), "{b}");
}

#[tokio::test]
async fn second_use_refused() {
    let st = state();
    let app = router(st.clone());
    let (s, h, _) = enrol(&app, &st, &secret()).await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    let cookie = set_session(&h)
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let (s, _, _) = post_form(&app, "/logout", &cookie, "").await;
    assert_eq!(s, StatusCode::SEE_OTHER);

    let (s, h, b) = enrol(&app, &st, &secret()).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert!(set_session(&h).is_none());
    assert!(b.contains("Enrol failed"), "{b}");
    assert!(sessions(&st).is_empty());
}

#[tokio::test]
async fn unset_secret_refused() {
    let st = state_with("EMAIL_TEST_A9_ENROL_NEVER_SET");
    let app = router(st.clone());
    let (s, _, b) = get(&app, "/auth/enrol", "").await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        !b.contains(r#"name="secret""#),
        "no form without a secret: {b}"
    );
    let (s, h, _) = enrol(&app, &st, "").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert!(set_session(&h).is_none());
}

#[tokio::test]
async fn enrol_session_reaches_only_enrol_routes() {
    let st = state();
    let app = router(st.clone());
    let (_, h, _) = enrol(&app, &st, &secret()).await;
    let cookie = set_session(&h)
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();

    for uri in [
        "/containers/needs_answer",
        "/security",
        "/threads/1",
        "/search?q=x",
        "/sidebar",
    ] {
        let (s, h, _) = get(&app, uri, &cookie).await;
        assert_eq!(s, StatusCode::SEE_OTHER, "{uri}");
        assert_eq!(h[header::LOCATION], "/login", "{uri}");
    }

    // Passkey registration works with the enrol session.
    let mut soft = Soft::new(LOCAL, "localhost");
    let (s, opts) = post_json(&app, "/auth/passkey/register/start", &cookie, &json!({})).await;
    assert_eq!(s, StatusCode::OK, "{opts}");
    let (s, r) = post_json(
        &app,
        "/auth/passkey/register/finish",
        &cookie,
        &soft.create(&opts),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{r}");
    let n = st.db.with_conn(|c| auth::passkey_count(c)).unwrap();
    assert_eq!(n, 1);

    // So does setting the password; back to the enrol page.
    let (s, h, _) = post_form(
        &app,
        "/auth/password",
        &cookie,
        "password=correct+horse+battery&confirm=correct+horse+battery",
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert_eq!(h[header::LOCATION], "/auth/enrol?ok=password");
    let (_, _, b) = get(&app, "/auth/enrol?ok=password", &cookie).await;
    assert!(b.contains("Password saved."), "{b}");

    // The session is still the enrol one (no upgrade to full).
    let rows = sessions(&st);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].scope, "enrol");
    assert_eq!(
        rows[0].id_hash,
        session::hash_id(cookie.split('=').nth(1).unwrap())
    );
}

#[tokio::test]
async fn token_login_attempts_do_not_block_enrol() {
    let cfg = format!(
        "[server]\nauth_token_env = \"PATH\"\nenrol_secret_env = \"PATH\"\nbase_url = \"{LOCAL}\"\n[gmail]\nusername = \"me@gmail.com\"\n"
    );
    let mut st = state();
    st.cfg = Arc::new(Config::from_toml_str(&cfg).unwrap());
    let app = router(st.clone());
    for _ in 0..3 {
        post_form(&app, "/login", "", "token=nope").await;
    }
    let (s, _, _) = post_form(&app, "/login", "", "token=nope").await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS, "token gate closed");
    let (s, h, _) = post_form(
        &app,
        "/auth/enrol",
        "",
        &format!("secret={}", urlenc(&secret())),
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert!(set_session(&h).is_some());
}
