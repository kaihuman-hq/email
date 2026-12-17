//! Shared test helpers.
// Each test binary uses a different subset.
#![allow(dead_code)]

pub mod agent;
pub mod authn;
pub mod gcal;

use axum::Router;
use axum::extract::Request;
use axum::middleware::{self, Next};
use axum::response::Response;
use email_server::db::{self, auth};
use email_server::web::{self, AppState, session};

/// Raw id of the test session [`session_cookie`] creates (64 hex chars, like a real one).
pub const TEST_SID: &str = "7e57000000000000000000000000000000000000000000000000000000000001";

/// `web::router` behind a layer that plays the browser: requests without a
/// `Sec-Fetch-Site` header get `same-origin` (the request guard, `web/guard.rs`, refuses
/// non-GET requests with neither that header nor a matching `Origin`). Tests that
/// exercise the guard set the header themselves. The state's DB gets the test session
/// ([`session_cookie`]), so [`cookie`] / [`cookie_for`] authenticate.
pub fn router(state: AppState) -> Router {
    session_cookie(&state);
    test_device(&state);
    web::router(state).layer(middleware::from_fn(same_origin))
}

/// Create the test session ([`TEST_SID`], scope `full`) straight in the DB (no HTTP, no
/// throttle; once per DB) and return its `name=value` cookie for the state's `base_url`.
pub fn session_cookie(state: &AppState) -> String {
    let h = session::hash_id(TEST_SID);
    state
        .db
        .with_conn(|c| {
            let now = db::now_unix();
            if auth::get_session(c, &h, now)?.is_none() {
                auth::insert_session(
                    c,
                    &h,
                    now,
                    now + session::ABSOLUTE_SECS,
                    "test",
                    now + 600,
                    "full",
                )?;
            }
            Ok(())
        })
        .unwrap();
    cookie_for(&state.cfg.server.base_url)
}

/// A new random session (scope `full`) straight in the DB; `name=value`.
pub fn fresh_session_cookie(state: &AppState) -> String {
    let base = state.cfg.server.base_url.clone();
    let raw = state
        .db
        .with_conn(|c| session::create(c, "full", "test", db::now_unix()))
        .unwrap();
    format!("{}={raw}", session::cookie_name(&base))
}

/// The test-session cookie for a config with this `base_url`; valid once
/// [`session_cookie`] (or [`router`]) ran for that state.
pub fn cookie_for(base_url: &str) -> String {
    format!("{}={TEST_SID}", session::cookie_name(base_url))
}

/// [`cookie_for`] the default (loopback http) `base_url`.
pub fn cookie() -> String {
    cookie_for("http://127.0.0.1:8080")
}

async fn same_origin(mut req: Request, next: Next) -> Response {
    if !req.headers().contains_key("sec-fetch-site") {
        req.headers_mut()
            .insert("sec-fetch-site", "same-origin".parse().unwrap());
    }
    next.run(req).await
}

/// Next Gmail mutation a route queued (v20 WP-B): a non-`Wake` command on the channel, else
/// the oldest `imap_queue` row (removed). `None` when neither has one.
pub fn take_mutation(
    state: &AppState,
    rx: &mut tokio::sync::mpsc::Receiver<email_server::imap::ImapCommand>,
) -> Option<email_server::imap::ImapCommand> {
    use email_server::db::imap_queue;
    use email_server::imap::ImapCommand;
    while let Ok(cmd) = rx.try_recv() {
        if !matches!(cmd, ImapCommand::Wake) {
            return Some(cmd);
        }
    }
    state
        .db
        .with_conn(|c| {
            let Some(r) = imap_queue::due(c, i64::MAX, 1)?.into_iter().next() else {
                return Ok(None);
            };
            imap_queue::done(c, &[r.id])?;
            Ok(Some(ImapCommand::from(imap_queue::to_gmail_op(
                r.gm_thrid, r.op,
            ))))
        })
        .unwrap()
}

/// Raw Bearer token of the test device [`test_device`] creates.
pub const TEST_TOKEN: &str = "7e57000000000000000000000000000000000000000000000000000000000002";

/// `Authorization` value for `/api/v1` requests (the API takes Bearer device tokens only).
pub fn bearer() -> String {
    format!("Bearer {TEST_TOKEN}")
}

/// The test device ([`TEST_TOKEN`]) straight in the DB (once per DB).
pub fn test_device(state: &AppState) {
    let h = session::hash_id(TEST_TOKEN);
    state
        .db
        .with_conn(|c| {
            let now = db::now_unix();
            if email_server::db::devices::lookup(c, &h, now)?.is_none() {
                email_server::db::devices::insert(c, &h, "testdevice00", "Test device", now)?;
            }
            Ok(())
        })
        .unwrap();
}

/// Asserts that each `(method, path)` answers 401 without a token and 401 with only a valid
/// session cookie (the API takes Bearer device tokens only). For WP-S3 / WP-S4 route tests.
pub async fn api_guard(app: &Router, state: &AppState, routes: &[(&str, &str)]) {
    use axum::body::Body;
    use axum::http::{StatusCode, header};
    use tower::ServiceExt;
    let cookie = fresh_session_cookie(state);
    for &(method, path) in routes {
        for with_cookie in [false, true] {
            let mut b = Request::builder()
                .method(method)
                .uri(path)
                .header("sec-fetch-site", "same-origin")
                .header(header::CONTENT_TYPE, "application/json");
            if with_cookie {
                b = b.header(header::COOKIE, &cookie);
            }
            let res = app
                .clone()
                .oneshot(b.body(Body::from("{}")).unwrap())
                .await
                .unwrap();
            assert_eq!(
                res.status(),
                StatusCode::UNAUTHORIZED,
                "{method} {path} (session cookie: {with_cookie})"
            );
        }
    }
}
