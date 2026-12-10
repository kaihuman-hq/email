//! Passkeys (round 3, A6) through the router with a software authenticator: register,
//! login (with and without a password stage), step-up, replay, origin, https rule, counter.

mod common;
use common::authn::{Soft, UP};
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
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

const LOCAL: &str = "http://localhost:8080";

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

struct Res {
    status: StatusCode,
    headers: HeaderMap,
    body: Value,
}

async fn post_json(app: &Router, uri: &str, cookie: &str, body: &Value) -> Res {
    let mut b = Request::post(uri).header(header::CONTENT_TYPE, "application/json");
    if !cookie.is_empty() {
        b = b.header(header::COOKIE, cookie);
    }
    let res = app
        .clone()
        .oneshot(b.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    Res {
        status,
        headers,
        body,
    }
}

async fn post_form(app: &Router, uri: &str, cookie: &str, body: &str) -> (StatusCode, HeaderMap) {
    let mut b =
        Request::post(uri).header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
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

/// `name=value` of a cookie the response sets (non-deleting), by name.
fn set_cookie(h: &HeaderMap, name: &str) -> Option<String> {
    h.get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|v| v.starts_with(&format!("{name}=")) && !v.contains("Max-Age=0"))
        .map(|v| v.to_string())
}

fn first_part(c: &str) -> String {
    c.split(';').next().unwrap().to_string()
}

fn passkeys(st: &AppState) -> Vec<auth::PasskeyRow> {
    st.db.with_conn(|c| auth::list_passkeys(c)).unwrap()
}

/// Register `soft` with the test session (full, step-up open).
async fn register(app: &Router, cookie: &str, soft: &mut Soft) -> Res {
    let opts = post_json(app, "/auth/passkey/register/start", cookie, &json!({})).await;
    assert_eq!(opts.status, StatusCode::OK, "{}", opts.body);
    let mut fin = soft.create(&opts.body);
    fin["name"] = json!("Test key");
    post_json(app, "/auth/passkey/register/finish", cookie, &fin).await
}

async fn login(app: &Router, soft: &mut Soft) -> Res {
    let opts = post_json(app, "/auth/passkey/login/start", "", &json!({})).await;
    assert_eq!(opts.status, StatusCode::OK);
    let fin = soft.get(&opts.body);
    post_json(app, "/auth/passkey/login/finish", "", &fin).await
}

#[tokio::test]
async fn register_options_shape() {
    let st = state(LOCAL);
    let app = router(st.clone());
    let c = common::session_cookie(&st);
    let o = post_json(&app, "/auth/passkey/register/start", &c, &json!({}))
        .await
        .body;
    assert_eq!(o["rp"], json!({"id": "localhost", "name": "Mail"}));
    assert_eq!(o["user"]["name"], "owner");
    assert_eq!(o["user"]["displayName"], "Owner");
    assert_eq!(
        o["challenge"].as_str().unwrap().len(),
        75,
        "stateless: nonce + expiry + MAC"
    );
    assert_eq!(
        o["pubKeyCredParams"],
        json!([{"type":"public-key","alg":-7},{"type":"public-key","alg":-257}])
    );
    assert_eq!(o["authenticatorSelection"]["userVerification"], "required");
    assert_eq!(o["authenticatorSelection"]["residentKey"], "required");
    assert_eq!(o["attestation"], "none");
    assert_eq!(o["excludeCredentials"], json!([]));
}

#[tokio::test]
async fn register_then_login_without_password() {
    let st = state(LOCAL);
    let app = router(st.clone());
    let c = common::session_cookie(&st);
    let mut soft = Soft::new(LOCAL, "localhost");
    let r = register(&app, &c, &mut soft).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let pk = passkeys(&st);
    assert_eq!(pk.len(), 1);
    assert_eq!(pk[0].name, "Test key");
    assert_eq!(pk[0].alg, -7);

    // Second registration of the same key lists it in excludeCredentials.
    let o = post_json(&app, "/auth/passkey/register/start", &c, &json!({}))
        .await
        .body;
    assert_eq!(o["excludeCredentials"][0]["id"], pk[0].cred_id);

    let r = login(&app, &mut soft).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body, json!({"next": "/"}));
    let sc = set_cookie(&r.headers, "mail_session").expect("session cookie");
    let sid = first_part(&sc);
    let row = st
        .db
        .with_conn(|cn| {
            auth::get_session(
                cn,
                &session::hash_id(sid.split_once('=').unwrap().1),
                db::now_unix(),
            )
        })
        .unwrap()
        .unwrap();
    assert_eq!(row.scope, "full");
    assert!(row.stepup_until > db::now_unix() + 500);
    let pk = passkeys(&st);
    assert_eq!(pk[0].sign_count, 1);
    assert!(pk[0].last_used.is_some());
}

#[tokio::test]
async fn login_with_password_stage() {
    let st = state(LOCAL);
    let app = router(st.clone());
    let c = common::session_cookie(&st);
    let mut soft = Soft::new(LOCAL, "localhost");
    assert_eq!(register(&app, &c, &mut soft).await.status, StatusCode::OK);
    let pw = "password=correct+horse+battery&confirm=correct+horse+battery";
    assert_eq!(
        post_form(&app, "/auth/password", &c, pw).await.0,
        StatusCode::SEE_OTHER
    );

    let r = login(&app, &mut soft).await;
    assert_eq!(r.body, json!({"next": "password"}));
    assert!(
        set_cookie(&r.headers, "mail_session").is_none(),
        "no session yet"
    );
    let pre = set_cookie(&r.headers, "mail_pre").expect("pre ticket");
    assert!(
        pre.contains("HttpOnly") && pre.contains("Max-Age=300"),
        "{pre}"
    );
    let pre = first_part(&pre);

    // Wrong password: 401, ticket used up, counter +1.
    let (s, _) = post_form(
        &app,
        "/auth/password/login",
        &pre,
        "password=wrong+horse+battery",
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert_eq!(st.db.with_conn(|c| auth::pw_fail_get(c)).unwrap().0, 1);
    let (s, _) = post_form(
        &app,
        "/auth/password/login",
        &pre,
        "password=correct+horse+battery",
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED, "ticket is single use");
    assert_eq!(
        st.db.with_conn(|c| auth::pw_fail_get(c)).unwrap().0,
        1,
        "untouched"
    );

    let r = login(&app, &mut soft).await;
    let pre = first_part(&set_cookie(&r.headers, "mail_pre").unwrap());
    let (s, h) = post_form(
        &app,
        "/auth/password/login",
        &pre,
        "password=correct+horse+battery",
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert_eq!(h[header::LOCATION], "/");
    assert!(set_cookie(&h, "mail_session").is_some());
    assert_eq!(st.db.with_conn(|c| auth::pw_fail_get(c)).unwrap(), (0, 0));
}

#[tokio::test]
async fn password_login_needs_ticket_and_honours_lock() {
    let st = state(LOCAL);
    let app = router(st.clone());
    let (s, _) = post_form(
        &app,
        "/auth/password/login",
        "",
        "password=whatever+long+enough",
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _) = post_form(
        &app,
        "/auth/password/login",
        "mail_pre=deadbeef",
        "password=whatever+long+enough",
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert_eq!(st.db.with_conn(|c| auth::pw_fail_get(c)).unwrap(), (0, 0));

    // Locked: a valid ticket still gets 429 without checking the password.
    let c = common::session_cookie(&st);
    let mut soft = Soft::new(LOCAL, "localhost");
    assert_eq!(register(&app, &c, &mut soft).await.status, StatusCode::OK);
    let pw = "password=correct+horse+battery&confirm=correct+horse+battery";
    post_form(&app, "/auth/password", &c, pw).await;
    // 15 failures = the 900 s lock (5 would lock for 1 s, which a loaded box can outlast).
    st.db
        .with_conn(|c| {
            for _ in 0..15 {
                auth::pw_fail_record(c, db::now_unix())?;
            }
            Ok(())
        })
        .unwrap();
    let r = login(&app, &mut soft).await;
    let pre = first_part(&set_cookie(&r.headers, "mail_pre").unwrap());
    let (s, _) = post_form(
        &app,
        "/auth/password/login",
        &pre,
        "password=correct+horse+battery",
    )
    .await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn replayed_login_response_fails() {
    let st = state(LOCAL);
    let app = router(st.clone());
    let c = common::session_cookie(&st);
    let mut soft = Soft::new(LOCAL, "localhost");
    register(&app, &c, &mut soft).await;
    let opts = post_json(&app, "/auth/passkey/login/start", "", &json!({})).await;
    let fin = soft.get(&opts.body);
    let ok = post_json(&app, "/auth/passkey/login/finish", "", &fin).await;
    assert_eq!(ok.status, StatusCode::OK);
    let again = post_json(&app, "/auth/passkey/login/finish", "", &fin).await;
    assert_eq!(again.status, StatusCode::UNAUTHORIZED);
    assert_eq!(again.body, json!({"error": "Login failed"}));
}

#[tokio::test]
async fn wrong_origin_uv_off_and_counter_regression_fail() {
    let st = state(LOCAL);
    let app = router(st.clone());
    let c = common::session_cookie(&st);
    let mut soft = Soft::new(LOCAL, "localhost");
    register(&app, &c, &mut soft).await;

    soft.origin = "http://localhost:9999".into();
    assert_eq!(
        login(&app, &mut soft).await.status,
        StatusCode::UNAUTHORIZED
    );
    soft.origin = LOCAL.into();

    soft.flags = UP;
    assert_eq!(
        login(&app, &mut soft).await.status,
        StatusCode::UNAUTHORIZED
    );
    soft.flags = UP | common::authn::UV;

    soft.count = 10;
    assert_eq!(login(&app, &mut soft).await.status, StatusCode::OK);
    soft.count = 3; // next get() signs with 4 <= 11
    assert_eq!(
        login(&app, &mut soft).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(passkeys(&st)[0].sign_count, 11);
}

#[tokio::test]
async fn login_challenge_not_usable_for_stepup_or_register() {
    let st = state(LOCAL);
    let app = router(st.clone());
    let c = common::session_cookie(&st);
    let mut soft = Soft::new(LOCAL, "localhost");
    register(&app, &c, &mut soft).await;
    let opts = post_json(&app, "/auth/passkey/login/start", "", &json!({})).await;
    let fin = soft.get(&opts.body);
    let r = post_json(&app, "/auth/stepup/finish", &c, &fin).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn stepup_renews_window() {
    let st = state(LOCAL);
    let app = router(st.clone());
    let c = common::session_cookie(&st);
    let mut soft = Soft::new(LOCAL, "localhost");
    register(&app, &c, &mut soft).await;
    let h = session::hash_id(c.split_once('=').unwrap().1);
    st.db
        .with_conn(|cn| {
            auth::set_stepup(cn, &h, 0)?;
            Ok(())
        })
        .unwrap();
    // Without step-up, adding a passkey is refused.
    let r = post_json(&app, "/auth/passkey/register/start", &c, &json!({})).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(r.body, json!({"error": "stepup"}));

    let opts = post_json(&app, "/auth/stepup/start", &c, &json!({})).await;
    assert_eq!(opts.status, StatusCode::OK);
    assert_eq!(opts.body["userVerification"], "required");
    assert_eq!(opts.body["allowCredentials"], json!([]));
    let fin = soft.get(&opts.body);
    let r = post_json(&app, "/auth/stepup/finish", &c, &fin).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let row = st
        .db
        .with_conn(|cn| auth::get_session(cn, &h, db::now_unix()))
        .unwrap()
        .unwrap();
    assert!(row.stepup_until > db::now_unix() + 500);
    assert_eq!(
        post_json(&app, "/auth/passkey/register/start", &c, &json!({}))
            .await
            .status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn register_refused_on_plain_http() {
    let base = "http://mail.example.test";
    let st = state(base);
    let app = router(st.clone());
    let c = common::session_cookie(&st);
    let r = post_json(&app, "/auth/passkey/register/start", &c, &json!({})).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(r.body, json!({"error": "https required"}));
}

#[tokio::test]
async fn https_uses_host_prefixed_pre_cookie() {
    let base = "https://mail.example.test";
    let st = state(base);
    let app = router(st.clone());
    let c = common::session_cookie(&st);
    let mut soft = Soft::new(base, "mail.example.test");
    let r = register(&app, &c, &mut soft).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let pw = "password=correct+horse+battery&confirm=correct+horse+battery";
    post_form(&app, "/auth/password", &c, pw).await;
    let r = login(&app, &mut soft).await;
    let pre = set_cookie(&r.headers, "__Host-mail_pre").expect("host cookie");
    assert!(pre.contains("Secure") && pre.contains("Path=/"), "{pre}");
}

#[tokio::test]
async fn anonymous_cannot_register_or_stepup() {
    let st = state(LOCAL);
    let app = router(st.clone());
    for p in [
        "/auth/passkey/register/start",
        "/auth/passkey/register/finish",
        "/auth/stepup/start",
        "/auth/stepup/finish",
    ] {
        let r = post_json(&app, p, "", &json!({})).await;
        assert_eq!(r.status, StatusCode::SEE_OTHER, "{p}");
    }
}

#[tokio::test]
async fn login_start_flood_does_not_evict_owner_challenge() {
    let st = state(LOCAL);
    let app = router(st.clone());
    let c = common::session_cookie(&st);
    let mut soft = Soft::new(LOCAL, "localhost");
    register(&app, &c, &mut soft).await;
    let owner = post_json(&app, "/auth/passkey/login/start", "", &json!({})).await;
    for _ in 0..200 {
        let r = post_json(&app, "/auth/passkey/login/start", "", &json!({})).await;
        assert_eq!(r.status, StatusCode::OK);
    }
    let fin = soft.get(&owner.body);
    let r = post_json(&app, "/auth/passkey/login/finish", "", &fin).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
}

#[tokio::test]
async fn stepup_challenge_is_bound_to_its_session() {
    let st = state(LOCAL);
    let app = router(st.clone());
    let a = common::session_cookie(&st);
    let b = common::fresh_session_cookie(&st);
    let mut soft = Soft::new(LOCAL, "localhost");
    register(&app, &a, &mut soft).await;
    let opts = post_json(&app, "/auth/stepup/start", &a, &json!({})).await;
    let fin = soft.get(&opts.body);
    let r = post_json(&app, "/auth/stepup/finish", &b, &fin).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED, "other session");
    let r = post_json(&app, "/auth/stepup/finish", &a, &fin).await;
    assert_eq!(r.status, StatusCode::OK, "own session: {}", r.body);
    let r = post_json(&app, "/auth/stepup/finish", &a, &fin).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED, "replay");

    // A registration challenge is bound too.
    let opts = post_json(&app, "/auth/passkey/register/start", &a, &json!({})).await;
    let mut other = Soft::new(LOCAL, "localhost");
    let fin = other.create(&opts.body);
    let r = post_json(&app, "/auth/passkey/register/finish", &b, &fin).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.body);
}

fn urlenc(s: &str) -> String {
    s.bytes().map(|b| format!("%{b:02X}")).collect()
}

/// Token login (`PATH` is the token); the new session cookie `name=value`.
async fn token_login(app: &Router) -> String {
    let token = std::env::var("PATH").unwrap();
    let (s, h) = post_form(app, "/login", "", &format!("token={}", urlenc(&token))).await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    first_part(&set_cookie(&h, "mail_session").expect("session cookie"))
}

async fn get_body(app: &Router, uri: &str, cookie: &str) -> String {
    let req = Request::get(uri)
        .header(header::COOKIE, cookie)
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8_lossy(&b).into_owned()
}

#[tokio::test]
async fn token_login_needs_a_passkey_stepup_once_one_exists() {
    let st = state(LOCAL);
    let app = router(st.clone());
    let owner = common::session_cookie(&st);
    let mut soft = Soft::new(LOCAL, "localhost");
    register(&app, &owner, &mut soft).await;

    let t = token_login(&app).await;
    let r = post_json(&app, "/auth/passkey/register/start", &t, &json!({})).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(r.body, json!({"error": "stepup"}));
    let pw = "password=correct+horse+battery&confirm=correct+horse+battery";
    let (s, h) = post_form(&app, "/auth/password", &t, pw).await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert_eq!(h[header::LOCATION], "/security?err=stepup");
    assert!(
        st.db
            .with_conn(|c| auth::kv_get(c, "password_hash"))
            .unwrap()
            .is_none()
    );
    let page = get_body(&app, "/security", &t).await;
    assert!(page.contains(r#"data-auth="stepup""#), "{page}");

    let opts = post_json(&app, "/auth/stepup/start", &t, &json!({})).await;
    let fin = soft.get(&opts.body);
    assert_eq!(
        post_json(&app, "/auth/stepup/finish", &t, &fin)
            .await
            .status,
        StatusCode::OK
    );
    let (_, h) = post_form(&app, "/auth/password", &t, pw).await;
    assert_eq!(h[header::LOCATION], "/security?ok=password");
}

#[tokio::test]
async fn token_login_without_passkeys_keeps_the_bootstrap_window() {
    let st = state(LOCAL);
    let app = router(st.clone());
    let t = token_login(&app).await;
    let pw = "password=correct+horse+battery&confirm=correct+horse+battery";
    let (_, h) = post_form(&app, "/auth/password", &t, pw).await;
    assert_eq!(h[header::LOCATION], "/security?ok=password");
    let r = post_json(&app, "/auth/passkey/register/start", &t, &json!({})).await;
    assert_eq!(r.status, StatusCode::OK);
}
