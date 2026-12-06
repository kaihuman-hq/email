//! Login page and flow (round 3, A8): the four states (token on/off x passkey enrolled or
//! not), one generic error, the password stage page.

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
use email_server::web::AppState;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

const LOCAL: &str = "http://localhost:8080";
/// `PATH` is always set (token on); this one never is (token off).
const TOKEN_ON: &str = "PATH";
const TOKEN_OFF: &str = "EMAIL_TEST_A8_TOKEN_NEVER_SET";

fn state(token_env: &str) -> AppState {
    let cfg = format!(
        "[server]\nauth_token_env = \"{token_env}\"\nbase_url = \"{LOCAL}\"\n[gmail]\nusername = \"me@gmail.com\"\n"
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

fn enrol_key(st: &AppState) {
    st.db
        .with_conn(|c| auth::insert_passkey(c, "k1", &[1, 2, 3], -7, 0, "Key", db::now_unix()))
        .unwrap();
}

async fn send(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, String) {
    let res = app.clone().oneshot(req).await.unwrap();
    let (s, h) = (res.status(), res.headers().clone());
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (s, h, String::from_utf8_lossy(&b).into_owned())
}

async fn get(app: &Router, uri: &str) -> (StatusCode, String) {
    let (s, _, b) = send(app, Request::get(uri).body(Body::empty()).unwrap()).await;
    (s, b)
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

async fn post_json(
    app: &Router,
    uri: &str,
    cookie: &str,
    body: &Value,
) -> (StatusCode, HeaderMap, Value) {
    let mut b = Request::post(uri).header(header::CONTENT_TYPE, "application/json");
    if !cookie.is_empty() {
        b = b.header(header::COOKIE, cookie);
    }
    let (s, h, t) = send(app, b.body(Body::from(body.to_string())).unwrap()).await;
    (s, h, serde_json::from_str(&t).unwrap_or(Value::Null))
}

fn has_token_form(b: &str) -> bool {
    b.contains(r#"action="/login""#) && b.contains(r#"name="token""#)
}
fn has_passkey(b: &str) -> bool {
    b.contains(r#"data-auth="login""#)
}
fn has_script(b: &str) -> bool {
    b.contains("/assets/auth.js")
}
fn has_enrol_help(b: &str) -> bool {
    b.contains("AUTH_ENROLL") && b.contains(r#"href="/auth/enrol""#)
}

#[tokio::test]
async fn state_a_token_on_nothing_enrolled() {
    let app = router(state(TOKEN_ON));
    let (s, b) = get(&app, "/login").await;
    assert_eq!(s, StatusCode::OK);
    assert!(has_token_form(&b), "{b}");
    assert!(!has_passkey(&b), "{b}");
    assert!(!has_script(&b), "auth.js only with a passkey button: {b}");
    assert!(!has_enrol_help(&b), "{b}");
}

#[tokio::test]
async fn state_b_token_on_and_enrolled() {
    let st = state(TOKEN_ON);
    enrol_key(&st);
    let app = router(st);
    let (_, b) = get(&app, "/login").await;
    assert!(has_token_form(&b), "{b}");
    assert!(has_passkey(&b), "{b}");
    assert!(has_script(&b), "{b}");
    assert!(
        b.contains("data-auth-password hidden>"),
        "password stage hidden until the passkey: {b}"
    );
    assert!(b.contains(r#"action="/auth/password/login""#), "{b}");
    assert!(!has_enrol_help(&b), "{b}");
}

#[tokio::test]
async fn state_c_token_off_and_enrolled() {
    let st = state(TOKEN_OFF);
    enrol_key(&st);
    let app = router(st);
    let (_, b) = get(&app, "/login").await;
    assert!(!has_token_form(&b), "{b}");
    assert!(!b.contains(r#"name="token""#), "{b}");
    assert!(has_passkey(&b), "{b}");
    assert!(has_script(&b), "{b}");
    assert!(!has_enrol_help(&b), "{b}");
}

#[tokio::test]
async fn state_d_token_off_nothing_enrolled() {
    let app = router(state(TOKEN_OFF));
    let (s, b) = get(&app, "/login").await;
    assert_eq!(s, StatusCode::OK);
    assert!(!has_token_form(&b), "{b}");
    assert!(!has_passkey(&b), "{b}");
    assert!(!has_script(&b), "{b}");
    assert!(has_enrol_help(&b), "{b}");
    assert!(b.contains("fly secrets set AUTH_ENROLL="), "{b}");
    assert!(b.contains("15 min"), "{b}");
}

#[tokio::test]
async fn wrong_token_says_login_failed() {
    let app = router(state(TOKEN_ON));
    let (s, _, b) = post_form(&app, "/login", "", "token=nope").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert!(b.contains("Login failed"), "{b}");
    assert!(!b.contains("Wrong token"), "{b}");
    // Throttled attempt: same text.
    let (s, _, b) = post_form(&app, "/login", "", "token=nope").await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS);
    assert!(b.contains("Login failed"), "{b}");
    assert!(has_token_form(&b), "{b}");
}

#[tokio::test]
async fn token_post_when_token_unset_says_login_failed() {
    let app = router(state(TOKEN_OFF));
    let (s, _, b) = post_form(&app, "/login", "", "token=nope").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert!(b.contains("Login failed"), "{b}");
    assert!(!b.contains("not configured"), "{b}");
}

#[tokio::test]
async fn password_failure_renders_login_page() {
    let st = state(TOKEN_OFF);
    enrol_key(&st);
    let app = router(st.clone());
    // No pre-auth ticket.
    let (s, h, b) = post_form(&app, "/auth/password/login", "", "password=whatever").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert!(
        h[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/html"),
        "{h:?}"
    );
    assert!(b.contains("Login failed"), "{b}");
    assert!(has_passkey(&b), "start over with the passkey: {b}");
    // Locked: 429, same page and text.
    st.db
        .with_conn(|c| {
            for _ in 0..6 {
                auth::pw_fail_record(c, db::now_unix())?;
            }
            Ok(())
        })
        .unwrap();
    let c = common::session_cookie(&st);
    let mut soft = Soft::new(LOCAL, "localhost");
    let opts = post_json(&app, "/auth/passkey/register/start", &c, &json!({}))
        .await
        .2;
    let fin = soft.create(&opts);
    assert_eq!(
        post_json(&app, "/auth/passkey/register/finish", &c, &fin)
            .await
            .0,
        StatusCode::OK
    );
    st.db
        .with_conn(|c| auth::kv_set(c, "password_hash", "$argon2id$x"))
        .unwrap();
    let opts = post_json(&app, "/auth/passkey/login/start", "", &json!({}))
        .await
        .2;
    let (_, h, r) = post_json(&app, "/auth/passkey/login/finish", "", &soft.get(&opts)).await;
    assert_eq!(r, json!({"next": "password"}));
    let pre = h
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|v| v.to_str().unwrap().to_string())
        .find(|v| v.starts_with("mail_pre="))
        .unwrap();
    let pre = pre.split(';').next().unwrap();
    let (s, _, b) = post_form(&app, "/auth/password/login", pre, "password=whatever").await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS);
    assert!(b.contains("Login failed"), "{b}");
}

#[tokio::test]
async fn passkey_failure_is_generic() {
    let st = state(TOKEN_OFF);
    enrol_key(&st);
    let app = router(st);
    let mut soft = Soft::new(LOCAL, "localhost");
    let opts = post_json(&app, "/auth/passkey/login/start", "", &json!({}))
        .await
        .2;
    let (s, _, r) = post_json(&app, "/auth/passkey/login/finish", "", &soft.get(&opts)).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert_eq!(r, json!({"error": "Login failed"}));
}

#[tokio::test]
async fn password_stage_page() {
    let st = state(TOKEN_OFF);
    enrol_key(&st);
    let app = router(st);
    let (s, b) = get(&app, "/login?step=password").await;
    assert_eq!(s, StatusCode::OK);
    assert!(b.contains(r#"action="/auth/password/login""#), "{b}");
    assert!(
        b.contains("<div data-auth-password>"),
        "visible password block: {b}"
    );
    assert!(!b.contains("data-auth-password hidden>"), "{b}");
    assert!(b.contains(r#"name="password""#), "{b}");
    assert!(b.contains(r#"autocomplete="current-password""#), "{b}");
}

#[tokio::test]
async fn password_stage_needs_a_passkey() {
    // Nothing enrolled: `?step=password` changes nothing.
    let app = router(state(TOKEN_ON));
    let (_, b) = get(&app, "/login?step=password").await;
    assert!(!b.contains("/auth/password/login"), "{b}");
    assert!(has_token_form(&b), "{b}");
}

#[tokio::test]
async fn token_unset_login_leaves_the_gate_alone() {
    let st = state(TOKEN_OFF);
    let app = router(st.clone());
    let (s, _, b) = post_form(&app, "/login", "", "token=nope").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert!(b.contains("Login failed"), "{b}");
    assert_eq!(
        st.db
            .with_conn(|c| auth::kv_get(c, "token_login_at"))
            .unwrap(),
        None
    );
    let (s, _, _) = post_form(&app, "/login", "", "token=nope").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED, "never 429");
}
