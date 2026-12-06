//! `/security` page (round 3, A7): passkeys, password, sessions, token state, step-up rules.

mod common;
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
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

fn state(token_env: &str) -> AppState {
    let cfg = format!(
        "[server]\nauth_token_env = \"{token_env}\"\nbase_url = \"http://127.0.0.1:8080\"\n[gmail]\nusername = \"me@gmail.com\"\n"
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

fn add_key(st: &AppState, id: &str, name: &str) {
    st.db
        .with_conn(|c| auth::insert_passkey(c, id, &[1, 2, 3], -7, 0, name, db::now_unix()))
        .unwrap();
}

fn names(st: &AppState) -> Vec<String> {
    st.db
        .with_conn(|c| {
            Ok(auth::list_passkeys(c)?
                .into_iter()
                .map(|k| k.name)
                .collect())
        })
        .unwrap()
}

async fn send(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, String) {
    let res = app.clone().oneshot(req).await.unwrap();
    let (s, h) = (res.status(), res.headers().clone());
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (s, h, String::from_utf8_lossy(&b).into_owned())
}

async fn get(app: &Router, uri: &str, cookie: &str) -> (StatusCode, HeaderMap, String) {
    send(
        app,
        Request::get(uri)
            .header(header::COOKIE, cookie)
            .body(Body::empty())
            .unwrap(),
    )
    .await
}

async fn post(
    app: &Router,
    uri: &str,
    cookie: &str,
    body: &str,
) -> (StatusCode, HeaderMap, String) {
    send(
        app,
        Request::post(uri)
            .header(header::COOKIE, cookie)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(body.to_string()))
            .unwrap(),
    )
    .await
}

fn location(h: &HeaderMap) -> String {
    h.get(header::LOCATION).unwrap().to_str().unwrap().into()
}

fn end_stepup(st: &AppState, cookie: &str) {
    let h = session::hash_id(cookie.split_once('=').unwrap().1);
    st.db
        .with_conn(|c| auth::set_stepup(c, &h, 0).map(|_| ()))
        .unwrap();
}

#[tokio::test]
async fn page_renders_passkeys_sessions_and_token_state() {
    let st = state("PATH");
    add_key(&st, "cred-a", "Laptop <b>x</b>");
    add_key(&st, "cred-b", "Phone");
    let app = router(st.clone());
    let c = common::session_cookie(&st);
    let _other = common::fresh_session_cookie(&st);
    let (s, _, body) = get(&app, "/security", &c).await;
    assert_eq!(s, StatusCode::OK);
    assert!(body.contains("Laptop &lt;b&gt;x&lt;/b&gt;"), "{body}");
    assert!(!body.contains("<b>x</b>"));
    assert!(body.contains("Phone"));
    assert!(body.contains("Token login: <strong>on</strong>"), "{body}");
    assert!(body.contains("confirmed until"), "{body}");
    assert!(body.contains("this session"), "{body}");
    assert_eq!(body.matches("data-session").count(), 2, "{body}");
    assert!(body.contains("/assets/auth.js"));
    assert!(body.contains("/sessions/revoke-all"));
    assert!(!body.contains("onclick"));

    let off = state("EMAIL_NO_SUCH_VAR_A7");
    let app = router(off.clone());
    let c = common::session_cookie(&off);
    end_stepup(&off, &c);
    let (_, _, body) = get(&app, "/security", &c).await;
    assert!(body.contains("Token login: <strong>off</strong>"), "{body}");
    assert!(body.contains("fresh login"), "no passkey yet: {body}");
}

#[tokio::test]
async fn stepup_button_when_window_over() {
    let st = state("PATH");
    add_key(&st, "cred-a", "Laptop");
    let app = router(st.clone());
    let c = common::session_cookie(&st);
    end_stepup(&st, &c);
    let (_, _, body) = get(&app, "/security", &c).await;
    assert!(body.contains(r#"data-auth="stepup""#), "{body}");
}

#[tokio::test]
async fn rename_works_and_is_trimmed() {
    let st = state("PATH");
    add_key(&st, "cred-a", "Laptop");
    let app = router(st.clone());
    let c = common::session_cookie(&st);
    let (s, h, _) = post(
        &app,
        "/security/passkeys/cred-a/rename",
        &c,
        "name=%20Work%20key%20",
    )
    .await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert_eq!(location(&h), "/security?ok=renamed");
    assert_eq!(names(&st), ["Work key"]);
    let (_, h, _) = post(&app, "/security/passkeys/cred-a/rename", &c, "name=").await;
    assert_eq!(location(&h), "/security?err=name");
    assert_eq!(names(&st), ["Work key"]);
}

#[tokio::test]
async fn remove_needs_stepup_and_keeps_the_last() {
    let st = state("PATH");
    add_key(&st, "cred-a", "A");
    add_key(&st, "cred-b", "B");
    let app = router(st.clone());
    let c = common::session_cookie(&st);
    end_stepup(&st, &c);
    let (s, h, _) = post(&app, "/security/passkeys/cred-a/remove", &c, "").await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert_eq!(location(&h), "/security?err=stepup");
    assert_eq!(names(&st).len(), 2);

    let c = common::fresh_session_cookie(&st);
    let (_, h, _) = post(&app, "/security/passkeys/cred-a/remove", &c, "").await;
    assert_eq!(location(&h), "/security?ok=removed");
    assert_eq!(names(&st), ["B"]);
    let (_, h, _) = post(&app, "/security/passkeys/cred-b/remove", &c, "").await;
    assert_eq!(location(&h), "/security?err=last");
    assert_eq!(names(&st), ["B"]);
    let (_, h, _) = post(&app, "/security/passkeys/nope/remove", &c, "").await;
    assert_eq!(location(&h), "/security?err=notfound");
}

#[tokio::test]
async fn enrol_scope_and_anonymous_are_refused() {
    let st = state("PATH");
    let app = router(st.clone());
    let raw = st
        .db
        .with_conn(|c| session::create(c, "enrol", "test", db::now_unix()))
        .unwrap();
    let ec = format!("mail_session={raw}");
    for (path, cookie) in [("/security", ec.as_str()), ("/security", "")] {
        let (s, h, _) = get(&app, path, cookie).await;
        assert_eq!(s, StatusCode::SEE_OTHER, "{path}");
        assert_eq!(location(&h), "/login");
    }
    add_key(&st, "cred-a", "A");
    add_key(&st, "cred-b", "B");
    let (s, _, _) = post(&app, "/security/passkeys/cred-a/remove", &ec, "").await;
    assert_eq!(s, StatusCode::SEE_OTHER);
    assert_eq!(names(&st).len(), 2);
    let (_, h, _) = post(&app, "/security/passkeys/cred-a/rename", &ec, "name=x").await;
    assert_eq!(location(&h), "/login");
    assert_eq!(names(&st), ["A", "B"]);
}
