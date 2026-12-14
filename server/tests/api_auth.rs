//! Mobile API auth (WP-S2): pairing codes, Bearer device tokens, scope `api` only under
//! `/api/v1/`, cookies ignored there, `/security` phone pairing and revoke behind step-up.

mod common;

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::{self, Db, auth, devices};
use email_server::sender::SenderRegistry;
use email_server::web::{self, AppState, mock, session};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

fn state() -> AppState {
    let cfg = "[server]\nauth_token_env = \"PATH\"\nbase_url = \"https://mail.test\"\n[gmail]\nusername = \"me@gmail.com\"\n";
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

/// The production router with nothing added (a phone sends no `Sec-Fetch-*` headers).
fn app(st: &AppState) -> Router {
    web::router_with_proxy_secret(st.clone(), None)
}

struct Res {
    status: StatusCode,
    location: Option<String>,
    body: String,
}

impl Res {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|e| panic!("{e}: {}", self.body))
    }
    fn error_code(&self) -> String {
        self.json()["error"]["code"].as_str().unwrap().to_owned()
    }
}

async fn run(app: &Router, req: Request<Body>) -> Res {
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let location = res
        .headers()
        .get(header::LOCATION)
        .map(|v| v.to_str().unwrap().to_owned());
    let body = res.into_body().collect().await.unwrap().to_bytes();
    Res {
        status,
        location,
        body: String::from_utf8_lossy(&body).into_owned(),
    }
}

fn json_req(method: &str, uri: &str, bearer: Option<&str>, body: &Value) -> Request<Body> {
    let mut b = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(t) = bearer {
        b = b.header(header::AUTHORIZATION, format!("Bearer {t}"));
    }
    b.body(Body::from(body.to_string())).unwrap()
}

/// Open the `/pair` gate again (it allows one attempt per second).
fn reset_gate(st: &AppState) {
    st.db
        .with_conn(|c| auth::kv_set(c, devices::PAIR_GATE, "0"))
        .unwrap();
}

fn new_code(st: &AppState, now: i64) -> String {
    st.db
        .with_conn(|c| devices::new_pair_code(c, now))
        .unwrap()
        .0
}

async fn pair(app: &Router, st: &AppState, code: &str) -> Res {
    reset_gate(st);
    run(
        app,
        json_req(
            "POST",
            "/api/v1/pair",
            None,
            &json!({"code": code, "device": "Test iPhone"}),
        ),
    )
    .await
}

/// Pair with a fresh code; the Bearer token.
async fn paired(app: &Router, st: &AppState) -> String {
    let code = new_code(st, db::now_unix());
    let r = pair(app, st, &code).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    r.json()["token"].as_str().unwrap().to_owned()
}

async fn put_device(app: &Router, bearer: Option<&str>, body: &Value) -> Res {
    run(app, json_req("PUT", "/api/v1/device", bearer, body)).await
}

fn device_rows(st: &AppState) -> i64 {
    st.db
        .with_conn(|c| Ok(c.query_row("SELECT COUNT(*) FROM devices", [], |r| r.get(0))?))
        .unwrap()
}

#[tokio::test]
async fn pair_gives_a_64_hex_token_stored_only_as_its_hash() {
    let st = state();
    let app = app(&st);
    let code = new_code(&st, db::now_unix());
    assert_eq!(code.len(), 8);
    assert!(
        code.bytes()
            .all(|b| b"ABCDEFGHJKMNPQRSTUVWXYZ23456789".contains(&b)),
        "{code}"
    );
    // Lower case, dash and spaces are normalised away.
    let typed = format!(" {}-{} ", &code[..4], &code[4..]).to_lowercase();
    let r = pair(&app, &st, &typed).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let j = r.json();
    let token = j["token"].as_str().unwrap();
    let device_id = j["device_id"].as_str().unwrap();
    assert_eq!(token.len(), 64);
    assert!(
        token
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    );
    assert!(!device_id.is_empty() && device_id != token);
    let (hash, stored_label, raw_hits): (String, String, i64) = st
        .db
        .with_conn(|c| {
            Ok(c.query_row(
                "SELECT id_hash, label, (SELECT COUNT(*) FROM devices WHERE id_hash = ?1
                    OR device_id = ?1 OR label = ?1 OR apns_token = ?1) FROM devices",
                [token],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?)
        })
        .unwrap();
    assert_eq!(hash, session::hash_id(token));
    assert_eq!(stored_label, "Test iPhone");
    assert_eq!(raw_hits, 0, "the raw token is nowhere");
    // No plain code in auth_kv either (it is gone after use anyway).
    let kv: i64 = st
        .db
        .with_conn(|c| {
            Ok(c.query_row(
                "SELECT COUNT(*) FROM auth_kv WHERE key LIKE ?1 OR value LIKE ?1",
                [format!("%{code}%")],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(kv, 0);

    // The Bearer token reaches a private API route.
    let r = put_device(
        &app,
        Some(token),
        &json!({"apns_token": "ab12CD", "apns_env": "sandbox", "hide_content": true}),
    )
    .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);
    let t = st.db.with_conn(|c| devices::push_targets(c)).unwrap();
    assert_eq!(t.len(), 1);
    assert_eq!(
        (
            t[0].apns_token.as_str(),
            t[0].apns_env.as_str(),
            t[0].hide_content
        ),
        ("ab12CD", "sandbox", true)
    );
    // Validation: env enum, token hex <= 200.
    for bad in [
        json!({"apns_env": "dev"}),
        json!({"apns_token": "xyz"}),
        json!({"apns_token": "a".repeat(201)}),
    ] {
        let r = put_device(&app, Some(token), &bad).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{bad}");
        assert_eq!(r.error_code(), "bad_request");
    }
}

#[tokio::test]
async fn code_is_single_use_and_a_new_code_voids_the_old() {
    let st = state();
    let app = app(&st);
    let code = new_code(&st, db::now_unix());
    assert_eq!(pair(&app, &st, &code).await.status, StatusCode::OK);
    let r = pair(&app, &st, &code).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert_eq!(r.error_code(), "bad_code");

    let old = new_code(&st, db::now_unix());
    let new = new_code(&st, db::now_unix());
    assert_eq!(pair(&app, &st, &old).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(pair(&app, &st, &new).await.status, StatusCode::OK);
    assert_eq!(device_rows(&st), 2);
}

#[tokio::test]
async fn code_expires_after_ten_minutes() {
    let st = state();
    let app = app(&st);
    let code = new_code(&st, db::now_unix() - devices::PAIR_SECS - 1);
    let r = pair(&app, &st, &code).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert_eq!(r.error_code(), "bad_code");
    assert_eq!(device_rows(&st), 0);
}

#[tokio::test]
async fn five_wrong_tries_void_the_code() {
    let st = state();
    let app = app(&st);
    // Four wrong tries leave the code usable.
    let code = new_code(&st, db::now_unix());
    for _ in 0..4 {
        assert_eq!(
            pair(&app, &st, "WRONGCDE").await.status,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(pair(&app, &st, &code).await.status, StatusCode::OK);
    // The fifth voids it.
    let code = new_code(&st, db::now_unix());
    for _ in 0..5 {
        assert_eq!(
            pair(&app, &st, "WRONGCDE").await.status,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(pair(&app, &st, &code).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(device_rows(&st), 1);
}

#[tokio::test]
async fn pair_has_its_own_one_per_second_gate() {
    let st = state();
    let app = app(&st);
    let code = new_code(&st, db::now_unix());
    let first = pair(&app, &st, "WRONGCDE").await;
    assert_eq!(first.status, StatusCode::BAD_REQUEST);
    // No gate reset: the right code is refused unverified.
    let r = run(
        &app,
        json_req(
            "POST",
            "/api/v1/pair",
            None,
            &json!({"code": code, "device": "x"}),
        ),
    )
    .await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(r.error_code(), "slow_down");
    // The refused attempt did not use up the code.
    assert_eq!(pair(&app, &st, &code).await.status, StatusCode::OK);
    // Token login keeps its own gate.
    assert!(
        st.db
            .with_conn(|c| auth::attempt_gate(c, auth::TOKEN_GATE, db::now_unix() * 1000 + 5_000))
            .unwrap()
    );
}

#[tokio::test]
async fn idle_ninety_days_and_revoke_end_a_device() {
    let st = state();
    let app = app(&st);
    let token = paired(&app, &st).await;
    let ok = put_device(&app, Some(&token), &json!({})).await;
    assert_eq!(ok.status, StatusCode::NO_CONTENT);
    st.db
        .with_conn(|c| {
            c.execute(
                "UPDATE devices SET last_seen = last_seen - ?1 - 1",
                [devices::IDLE_SECS],
            )?;
            Ok(())
        })
        .unwrap();
    let r = put_device(&app, Some(&token), &json!({})).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    assert_eq!(r.error_code(), "unauthorized");
    assert_eq!(device_rows(&st), 0, "idle row deleted");

    // DELETE /device revokes the calling device.
    let token = paired(&app, &st).await;
    let r = run(
        &app,
        json_req("DELETE", "/api/v1/device", Some(&token), &json!({})),
    )
    .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    assert_eq!(device_rows(&st), 0);
    let r = put_device(&app, Some(&token), &json!({})).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn bearer_needs_a_known_64_hex_token() {
    let st = state();
    let app = app(&st);
    let token = paired(&app, &st).await;
    for bad in [
        None,
        Some("nope".to_owned()),
        Some(token.to_uppercase()),
        Some(session::new_id()),
        Some(session::hash_id(&token)),
    ] {
        let r = put_device(&app, bad.as_deref(), &json!({})).await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{bad:?}");
        assert_eq!(r.error_code(), "unauthorized");
        assert!(r.location.is_none(), "never a redirect");
    }
    // Other schemes are not Bearer.
    let req = Request::put("/api/v1/device")
        .header(header::AUTHORIZATION, format!("Basic {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{}"))
        .unwrap();
    assert_eq!(run(&app, req).await.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn cookie_session_never_authorises_the_api() {
    let st = state();
    let app = app(&st);
    let cookie = common::session_cookie(&st);
    // The same cookie works on the web.
    let web_ok = Request::get("/sidebar")
        .header(header::COOKIE, &cookie)
        .header("hx-request", "true")
        .body(Body::empty())
        .unwrap();
    assert_eq!(run(&app, web_ok).await.status, StatusCode::OK);
    for (m, uri) in [
        ("PUT", "/api/v1/device"),
        ("GET", "/api/v1/home"),
        ("GET", "/api/v1"),
    ] {
        let req = Request::builder()
            .method(m)
            .uri(uri)
            .header(header::COOKIE, &cookie)
            .header("sec-fetch-site", "same-origin")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from("{}"))
            .unwrap();
        let r = run(&app, req).await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{m} {uri}");
        assert_eq!(r.error_code(), "unauthorized");
    }
}

#[tokio::test]
async fn cross_site_browser_post_with_cookies_is_401_not_a_guard_403() {
    let st = state();
    let app = app(&st);
    let cookie = common::session_cookie(&st);
    let req = Request::post("/api/v1/actions")
        .header(header::COOKIE, &cookie)
        .header("sec-fetch-site", "cross-site")
        .header("sec-fetch-mode", "cors")
        .header("origin", "https://evil.test")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"ops":[]}"#))
        .unwrap();
    let r = run(&app, req).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{}", r.body);
    assert_eq!(r.error_code(), "unauthorized");
}

#[tokio::test]
async fn device_token_never_authorises_web_paths() {
    let st = state();
    let app = app(&st);
    let token = paired(&app, &st).await;
    let hx = Request::get("/sidebar")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header("hx-request", "true")
        .body(Body::empty())
        .unwrap();
    assert_eq!(run(&app, hx).await.status, StatusCode::UNAUTHORIZED);
    for uri in ["/sidebar", "/security", "/api/v10/device", "/api/v1x"] {
        let req = Request::get(uri)
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::empty())
            .unwrap();
        let r = run(&app, req).await;
        assert_eq!(r.status, StatusCode::SEE_OTHER, "{uri}");
        assert_eq!(r.location.as_deref(), Some("/login"), "{uri}");
    }
    // As a session cookie the device token is unknown too.
    let req = Request::get("/sidebar")
        .header(header::COOKIE, format!("__Host-mail_session={token}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(run(&app, req).await.status, StatusCode::SEE_OTHER);
}

#[tokio::test]
async fn meta_and_pair_are_public() {
    let st = state();
    let app = app(&st);
    let r = run(
        &app,
        Request::get("/api/v1/meta").body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json()["api"], 1);
    let r = pair(&app, &st, "ABCDEFGH").await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert_eq!(r.error_code(), "bad_code");
    let r = run(
        &app,
        json_req("POST", "/api/v1/pair", None, &json!({"nope": 1})),
    )
    .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn mock_mode_pairs_with_any_code_and_touches_nothing() {
    let st = state();
    let app = mock::router(st.clone());
    let r = run(
        &app,
        json_req(
            "POST",
            "/api/v1/pair",
            None,
            &json!({"code": "anything", "device": "Sim"}),
        ),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.json(), json!({"token": "mock", "device_id": "mock"}));
    assert_eq!(device_rows(&st), 0);
    let r = put_device(&app, None, &json!({"hide_content": true})).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    let r = run(&app, json_req("DELETE", "/api/v1/device", None, &json!({}))).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
}

/// A same-origin form POST with a session cookie; `stepup` opens the step-up window.
async fn security_post(app: &Router, st: &AppState, uri: &str, stepup: bool) -> Res {
    let raw = session::new_id();
    st.db
        .with_conn(|c| {
            let now = db::now_unix();
            let until = if stepup { now + 600 } else { 0 };
            auth::insert_session(
                c,
                &session::hash_id(&raw),
                now,
                now + 3600,
                "passkey",
                until,
                "full",
            )
        })
        .unwrap();
    let req = Request::post(uri)
        .header(header::COOKIE, format!("__Host-mail_session={raw}"))
        .header("sec-fetch-site", "same-origin")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::empty())
        .unwrap();
    run(app, req).await
}

#[tokio::test]
async fn security_pairing_needs_step_up_and_shows_the_code_once() {
    let st = state();
    let app = app(&st);
    let r = security_post(&app, &st, "/security/devices/pair", false).await;
    assert_eq!(r.status, StatusCode::SEE_OTHER);
    assert_eq!(r.location.as_deref(), Some("/security?err=stepup"));
    let live: i64 = st
        .db
        .with_conn(|c| {
            Ok(c.query_row(
                "SELECT COUNT(*) FROM auth_kv WHERE key LIKE 'pair:%'",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(live, 0, "no code without step-up");

    let r = security_post(&app, &st, "/security/devices/pair", true).await;
    assert_eq!(r.status, StatusCode::OK);
    let at = r.body.find(r#"data-pair-code=""#).expect(&r.body) + 16;
    let code = &r.body[at..at + 8];
    assert!(
        r.body.contains(&format!("{}-{}", &code[..4], &code[4..])),
        "grouped code shown"
    );
    assert!(
        r.body.contains(&format!(
            "kmail://pair?s=https%3A%2F%2Fmail.test&amp;c={code}"
        )),
        "pairing link"
    );
    assert!(r.body.contains(r#"data-section="phones""#));
    // The code works once on the API.
    let token = {
        let p = pair(&app, &st, code).await;
        assert_eq!(p.status, StatusCode::OK, "{}", p.body);
        p.json()["token"].as_str().unwrap().to_owned()
    };
    // A plain GET of /security never shows a code again.
    let raw = session::new_id();
    st.db
        .with_conn(|c| {
            let now = db::now_unix();
            auth::insert_session(c, &session::hash_id(&raw), now, now + 3600, "", 0, "full")
        })
        .unwrap();
    let page = run(
        &app,
        Request::get("/security")
            .header(header::COOKIE, format!("__Host-mail_session={raw}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(!page.body.contains("data-pair-code"));
    assert!(page.body.contains("Test iPhone"), "device listed");

    // Revoke all sessions leaves the phone paired.
    let r = security_post(&app, &st, "/sessions/revoke-all", false).await;
    assert_eq!(r.status, StatusCode::SEE_OTHER);
    assert_eq!(device_rows(&st), 1);
    let r = put_device(&app, Some(&token), &json!({})).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn security_revoke_needs_step_up_and_removes_the_row() {
    let st = state();
    let app = app(&st);
    let token = paired(&app, &st).await;
    let id = st
        .db
        .with_conn(|c| devices::list(c, db::now_unix()))
        .unwrap()[0]
        .device_id
        .clone();
    let uri = format!("/security/devices/{id}/revoke");
    let r = security_post(&app, &st, &uri, false).await;
    assert_eq!(r.location.as_deref(), Some("/security?err=stepup"));
    assert_eq!(device_rows(&st), 1);
    let r = security_post(&app, &st, &uri, true).await;
    assert_eq!(r.location.as_deref(), Some("/security?ok=device-revoked"));
    assert_eq!(device_rows(&st), 0);
    let r = put_device(&app, Some(&token), &json!({})).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    let r = security_post(&app, &st, &uri, true).await;
    assert_eq!(r.location.as_deref(), Some("/security?err=device-gone"));
}

#[tokio::test]
async fn code_from_the_card_link_pairs_once() {
    let st = state();
    let app = app(&st);
    let r = security_post(&app, &st, "/security/devices/pair", true).await;
    assert_eq!(r.status, StatusCode::OK);
    let at = r.body.find(r#"href="kmail://pair?"#).expect(&r.body) + 6;
    let link = &r.body[at..at + r.body[at..].find('"').unwrap()];
    let link = link.replace("&amp;", "&");
    let query = link.strip_prefix("kmail://pair?").unwrap();
    let mut server = None;
    let mut code = None;
    for kv in query.split('&') {
        match kv.split_once('=') {
            Some(("s", v)) => server = Some(v.to_owned()),
            Some(("c", v)) => code = Some(v.to_owned()),
            _ => panic!("unexpected part {kv}"),
        }
    }
    assert_eq!(server.as_deref(), Some("https%3A%2F%2Fmail.test"));
    let code = code.expect("c=");
    assert!(
        r.body
            .contains(&format!(r#"data-copy="{}""#, link.replace('&', "&amp;")))
    );
    assert!(r.body.contains("data-expires=\""));
    assert_eq!(pair(&app, &st, &code).await.status, StatusCode::OK);
    let again = pair(&app, &st, &code).await;
    assert_eq!(again.status, StatusCode::BAD_REQUEST);
    assert_eq!(again.error_code(), "bad_code");
    assert_eq!(device_rows(&st), 1);
}

#[tokio::test]
async fn api_guard_covers_existing_api_paths() {
    let st = state();
    let app = app(&st);
    common::api_guard(
        &app,
        &st,
        &[
            ("GET", "/api/v1/home"),
            ("POST", "/api/v1/actions"),
            ("PUT", "/api/v1/device"),
        ],
    )
    .await;
}
