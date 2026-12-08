//! Connect flow: step-up, `state` (session-bound, single use), scope check, sealed storage,
//! disconnect.

mod common;
use axum::http::StatusCode;
use common::gcal::{self, REFRESH, send};
use email_server::calendar::{oauth, seal};
use email_server::db::{self, auth, calendar as dbc};
use email_server::web::{AppState, session};

const BASE: &str = "https://mail.test";

/// A session (scope `full`) whose step-up window is `stepup` seconds from now (negative = over).
fn session_with(st: &AppState, raw: &str, stepup: i64) -> String {
    let h = session::hash_id(raw);
    st.db
        .with_conn(|c| {
            let now = db::now_unix();
            auth::insert_session(c, &h, now, now + 3600, "test", now + stepup, "full")?;
            Ok(())
        })
        .unwrap();
    format!("{}={raw}", session::cookie_name(BASE))
}

const SID_A: &str = "a1a1000000000000000000000000000000000000000000000000000000000001";
const SID_B: &str = "b2b2000000000000000000000000000000000000000000000000000000000002";

fn state_of(location: &str) -> String {
    let q = location.split_once('?').unwrap().1;
    let v = q.split('&').find_map(|p| p.strip_prefix("state=")).unwrap();
    v.to_string()
}

#[tokio::test]
async fn connect_needs_the_step_up_window() {
    let (base, _m) = gcal::mock().await;
    let (app, st) = gcal::app(&base);
    let old = session_with(&st, SID_A, -10);
    let r = send(&app, "GET", "/calendar/connect", &old, None).await;
    assert_eq!(r.status, StatusCode::FOUND);
    assert_eq!(r.location.as_deref(), Some("/security?err=stepup"));
    let r = send(&app, "POST", "/calendar/disconnect", &old, None).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn connect_redirects_to_google_with_pkce_and_the_configured_origin() {
    let (base, _m) = gcal::mock().await;
    let (app, st) = gcal::app(&base);
    let ck = session_with(&st, SID_A, 300);
    let r = send(&app, "GET", "/calendar/connect", &ck, None).await;
    assert_eq!(r.status, StatusCode::FOUND);
    let loc = r.location.unwrap();
    assert!(loc.starts_with("https://accounts.test/auth?"), "{loc}");
    let state = state_of(&loc);
    let ch = oauth::challenge_s256(&oauth::verifier_for(&state));
    assert!(loc.contains(&format!("code_challenge={ch}")));
    assert!(loc.contains("code_challenge_method=S256"));
    assert!(loc.contains("redirect_uri=https%3A%2F%2Fmail.test%2Fcalendar%2Foauth%2Fcallback"));
    assert_eq!(loc.matches("scope=").count(), 1);
}

#[tokio::test]
async fn callback_needs_a_valid_single_use_state_of_this_session() {
    let (base, m) = gcal::mock().await;
    *m.grant_scope.lock().unwrap() = oauth::SCOPE.into();
    let (app, st) = gcal::app(&base);
    let a = session_with(&st, SID_A, 300);
    let b = session_with(&st, SID_B, 300);
    for uri in [
        "/calendar/oauth/callback?code=c",
        "/calendar/oauth/callback?code=c&state=junk",
    ] {
        assert_eq!(
            send(&app, "GET", uri, &a, None).await.status,
            StatusCode::BAD_REQUEST,
            "{uri}"
        );
    }
    let loc = send(&app, "GET", "/calendar/connect", &a, None)
        .await
        .location
        .unwrap();
    let state = state_of(&loc);
    // Another session cannot use it.
    let uri = format!("/calendar/oauth/callback?code=c&state={state}");
    assert_eq!(
        send(&app, "GET", &uri, &b, None).await.status,
        StatusCode::BAD_REQUEST
    );
    // The right session can, once.
    let ok = send(&app, "GET", &uri, &a, None).await;
    assert_eq!(
        (ok.status, ok.location.as_deref()),
        (StatusCode::FOUND, Some("/#calendar")),
        "{}",
        ok.text
    );
    assert_eq!(
        send(&app, "GET", &uri, &a, None).await.status,
        StatusCode::BAD_REQUEST
    );
    // The code went to the token endpoint with the PKCE verifier and the configured redirect.
    let tok = m
        .seen()
        .into_iter()
        .find(|s| s.body.contains("authorization_code"))
        .unwrap();
    assert!(
        tok.body
            .contains(&format!("code_verifier={}", oauth::verifier_for(&state)))
    );
    assert!(
        tok.body
            .contains("redirect_uri=https%3A%2F%2Fmail.test%2Fcalendar%2Foauth%2Fcallback")
    );
}

#[tokio::test]
async fn wrong_granted_scope_is_refused_and_nothing_is_stored() {
    let (base, m) = gcal::mock().await;
    *m.grant_scope.lock().unwrap() = "https://www.googleapis.com/auth/calendar.readonly".into();
    let (app, st) = gcal::app(&base);
    let ck = session_with(&st, SID_A, 300);
    let state = state_of(
        &send(&app, "GET", "/calendar/connect", &ck, None)
            .await
            .location
            .unwrap(),
    );
    let r = send(
        &app,
        "GET",
        &format!("/calendar/oauth/callback?code=c&state={state}"),
        &ck,
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert!(!r.text.contains(REFRESH));
    assert!(st.db.with_conn(|c| dbc::account_get(c)).unwrap().is_none());
}

#[tokio::test]
async fn success_stores_a_sealed_row_and_disconnect_clears_it() {
    let (base, m) = gcal::mock().await;
    *m.grant_scope.lock().unwrap() = format!("openid {}", oauth::SCOPE);
    m.events.lock().unwrap().push(gcal::ev(
        "a1",
        "Standup",
        "2026-12-15T10:00:00+01:00",
        "2026-12-15T10:30:00+01:00",
    ));
    let (app, st) = gcal::app(&base);
    let ck = session_with(&st, SID_A, 300);
    let state = state_of(
        &send(&app, "GET", "/calendar/connect", &ck, None)
            .await
            .location
            .unwrap(),
    );
    let r = send(
        &app,
        "GET",
        &format!("/calendar/oauth/callback?code=c&state={state}"),
        &ck,
        None,
    )
    .await;
    assert_eq!(r.status, StatusCode::FOUND);
    let acct = st.db.with_conn(|c| dbc::account_get(c)).unwrap().unwrap();
    assert!(
        !acct
            .token
            .windows(REFRESH.len())
            .any(|w| w == REFRESH.as_bytes()),
        "sealed"
    );
    let key = std::env::var("PATH").unwrap();
    assert_eq!(
        seal::open(&key, &acct.nonce, &acct.token).unwrap(),
        REFRESH.as_bytes()
    );
    // The sealed token now serves writable reads.
    let r = send(&app, "GET", &gcal::events_uri(), &ck, None).await;
    assert_eq!(
        (r.json["connected"].clone(), r.json["writable"].clone()),
        (true.into(), true.into())
    );
    assert_eq!(r.json["events"].as_array().unwrap().len(), 1);
    // Disconnect: revoke at Google, row and cache gone.
    let r = send(&app, "POST", "/calendar/disconnect", &ck, None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text);
    assert!(
        m.seen()
            .iter()
            .any(|s| s.path == "/revoke" && s.body.contains(&format!("token={REFRESH}")))
    );
    assert!(st.db.with_conn(|c| dbc::account_get(c)).unwrap().is_none());
    let n: i64 = st
        .db
        .with_conn(|c| Ok(c.query_row("SELECT COUNT(*) FROM cal_events", [], |r| r.get(0))?))
        .unwrap();
    assert_eq!(n, 0);
    let r = send(&app, "GET", &gcal::events_uri(), &ck, None).await;
    assert_eq!(r.json["connected"], false);
}
