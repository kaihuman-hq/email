//! WP-A security tests 2, 3, 9 (logs), 10: proxy header, token in query, Origin, GET, tracing
//! capture, start refusal, password lockout regression (V13).

mod common;
use std::io::Write;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use common::agent::*;
use email_server::db;

static LOG: Mutex<Vec<u8>> = Mutex::new(Vec::new());

struct Buf;
impl Write for Buf {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        LOG.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn capture() {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| {
        let sub = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::DEBUG)
            .with_writer(|| Buf)
            .finish();
        tracing::subscriber::set_global_default(sub).unwrap();
    });
}

#[tokio::test]
async fn without_proxy_header_the_subtree_is_404() {
    let st = state();
    let app = app(&st);
    let (_, access, _) = connect(&app, &st).await;
    for (m, p) in [
        ("POST", "/mcp"),
        ("POST", "/oauth/token"),
        ("GET", "/.well-known/oauth-authorization-server"),
        ("GET", "/oauth/authorize"),
    ] {
        let r = send(
            &app,
            Request::builder()
                .method(m)
                .uri(p)
                .header(header::AUTHORIZATION, format!("Bearer {access}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{p}");
        assert!(r.body.is_empty());
    }
    let r = send(
        &app,
        Request::post("/mcp")
            .header("x-proxy-auth", "wrong")
            .header(header::AUTHORIZATION, format!("Bearer {access}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
}

/// The agent subtree takes only the signed header: the raw secret (old Pages Function), a
/// stale or forged signature, or a signature for another request is 404. The web stack still
/// takes the raw secret during the switch.
#[tokio::test]
async fn agent_subtree_needs_a_fresh_signature_for_this_request() {
    use email_server::web::proxy_sig::{SKEW_SECS, sign};
    let st = state();
    let app = app(&st);
    let (_, access, _) = connect(&app, &st).await;
    let auth = format!("Bearer {access}");
    let now = db::now_unix();
    let call = |sig: Option<String>, raw: bool| {
        let mut b = Request::post("/mcp").header(header::AUTHORIZATION, &auth);
        if let Some(v) = sig {
            b = b.header("x-proxy-sig", v);
        }
        if raw {
            b = b.header("x-proxy-auth", SECRET);
        }
        b.header(header::CONTENT_TYPE, "application/json")
            .body(Body::from("{}"))
            .unwrap()
    };
    let good = sign(SECRET, now, ANTHROPIC_IP, "POST", "/mcp");
    assert_eq!(
        send(&app, call(Some(good.clone()), false)).await.status,
        StatusCode::OK
    );
    for (what, sig, raw) in [
        ("raw secret", None, true),
        (
            "other key",
            Some(sign("other", now, ANTHROPIC_IP, "POST", "/mcp")),
            false,
        ),
        (
            "stale",
            Some(sign(
                SECRET,
                now - SKEW_SECS - 5,
                ANTHROPIC_IP,
                "POST",
                "/mcp",
            )),
            false,
        ),
        (
            "other path",
            Some(sign(SECRET, now, ANTHROPIC_IP, "POST", "/oauth/token")),
            false,
        ),
        (
            "other method",
            Some(sign(SECRET, now, ANTHROPIC_IP, "GET", "/mcp")),
            false,
        ),
        (
            "forged ip",
            Some(good.replace(ANTHROPIC_IP, "160.79.104.11")),
            false,
        ),
    ] {
        let r = send(&app, call(sig, raw)).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{what}");
        assert!(r.body.is_empty(), "{what}");
    }
    let web = |b: axum::http::request::Builder| b.body(Body::empty()).unwrap();
    let r = send(
        &app,
        web(Request::get("/login").header("x-proxy-auth", SECRET)),
    )
    .await;
    assert_ne!(
        r.status,
        StatusCode::NOT_FOUND,
        "web stack keeps the raw secret for now"
    );
    let r = send(
        &app,
        web(Request::get("/login").header("x-proxy-sig", sign(SECRET, now, "", "GET", "/login"))),
    )
    .await;
    assert_ne!(r.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn token_in_query_origin_and_get() {
    let st = state();
    let app = app(&st);
    let (_, access, _) = connect(&app, &st).await;
    let auth = format!("Bearer {access}");
    let q = send(
        &app,
        rq("POST", &format!("/mcp?access_token={access}"))
            .header(header::AUTHORIZATION, &auth)
            .body(Body::from("{}"))
            .unwrap(),
    )
    .await;
    assert_eq!(q.status, StatusCode::BAD_REQUEST);
    let q2 = send(
        &app,
        rq("POST", "/mcp?x=1&access_token=")
            .header(header::AUTHORIZATION, &auth)
            .body(Body::from("{}"))
            .unwrap(),
    )
    .await;
    assert_eq!(q2.status, StatusCode::BAD_REQUEST);
    for origin in ["https://claude.ai", BASE, "null"] {
        let o = send(
            &app,
            rq("POST", "/mcp")
                .header(header::AUTHORIZATION, &auth)
                .header(header::ORIGIN, origin)
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await;
        assert_eq!(o.status, StatusCode::FORBIDDEN, "{origin}");
    }
    let g = send(
        &app,
        rq("GET", "/mcp")
            .header(header::AUTHORIZATION, &auth)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(g.status, StatusCode::METHOD_NOT_ALLOWED);
    // Body cap 256 KB.
    let big = send(
        &app,
        rq("POST", "/mcp")
            .header(header::AUTHORIZATION, &auth)
            .body(Body::from(vec![b' '; 256 * 1024 + 1]))
            .unwrap(),
    )
    .await;
    assert_eq!(big.status, StatusCode::PAYLOAD_TOO_LARGE);
    let tok = send(
        &app,
        rq("POST", "/oauth/token")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(vec![b'a'; 16 * 1024 + 1]))
            .unwrap(),
    )
    .await;
    assert_eq!(tok.status, StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn no_token_in_debug_logs() {
    capture();
    let st = state();
    let app = app(&st);
    let fl = to_consent(&app, &st).await;
    let r = consent(
        &app,
        &fl,
        &fl.session,
        "req={req}&decision=allow&scope=mail.search&life=7",
    )
    .await;
    let code = param(r.location().unwrap(), "code").unwrap();
    let t0 = token(&app, &st, &code_body(&fl, &code)).await.json();
    let (f, access, refresh) = (
        fl,
        t0["access_token"].as_str().unwrap().to_string(),
        t0["refresh_token"].as_str().unwrap().to_string(),
    );
    let t = token(&app, &st, &refresh_body(&f, &refresh)).await;
    let a2 = t.json()["access_token"].as_str().unwrap().to_string();
    // A client that puts the token in the query is refused; its URI is not logged by the agent subtree.
    send(
        &app,
        rq("POST", &format!("/mcp?access_token={a2}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    mcp(&app, &a2).await;
    tracing::debug!("capture works");
    let log = String::from_utf8_lossy(&LOG.lock().unwrap()).into_owned();
    assert!(log.contains("capture works"));
    for s in [&access, &refresh, &a2, &f.secret, &f.req, &code] {
        assert!(!log.contains(s.as_str()), "secret in log");
    }
}

#[test]
fn enabled_without_proxy_secret_refuses_to_start() {
    let st = state();
    for secret in [None, Some(String::new()), Some("  ".to_string())] {
        let r = email_server::web::router_with_mcp(
            st.clone(),
            secret,
            Duration::from_secs(5),
            echo_mcp(),
        );
        assert!(r.is_err());
    }
    let off = state_with(false, &[]);
    assert!(
        email_server::web::router_with_mcp(off, None, Duration::from_secs(5), echo_mcp()).is_ok()
    );
}

#[test]
fn try_router_reports_the_start_error() {
    // `proxy_secret_env` names an unset variable: the check is off, agents enabled -> Err.
    let mut cfg = (*state().cfg).clone();
    cfg.server.proxy_secret_env = "EMAIL_TEST_UNSET_PROXY_SECRET_9f3".into();
    let st = email_server::web::AppState {
        cfg: std::sync::Arc::new(cfg),
        ..state()
    };
    assert!(email_server::web::try_router(st).is_err());
}

#[tokio::test]
async fn password_login_lockout_regression_v13() {
    use email_server::db::auth;
    let st = state();
    let app = app(&st);
    let phc = email_server::auth::password::hash("correct horse battery".into())
        .await
        .unwrap();
    st.db
        .with_conn(|c| auth::kv_set(c, "password_hash", &phc))
        .unwrap();
    let n = st
        .db
        .with_conn(|c| {
            for _ in 0..5 {
                auth::pw_fail_record(c, email_server::db::now_unix())?;
            }
            auth::pw_fail_get(c)
        })
        .unwrap();
    assert!(n.1 > email_server::db::now_unix(), "locked");
    let r = send(
        &app,
        rq("POST", "/auth/password/login")
            .header("sec-fetch-site", "same-origin")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from("password=correct+horse+battery"))
            .unwrap(),
    )
    .await;
    assert!(
        r.status.is_client_error(),
        "locked login must fail: {}",
        r.status
    );
    assert!(common::agent::set_cookie(&r.headers, "__Host-mail_session").is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn agent_calls_share_one_concurrency_cap_of_4() {
    use axum::routing::post;
    let st = state();
    let slow = axum::Router::new().route(
        "/mcp",
        post(|| async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            "ok"
        }),
    );
    let app = email_server::web::router_with_mcp(
        st.clone(),
        Some(SECRET.into()),
        Duration::from_secs(30),
        slow,
    )
    .unwrap();
    let tok = st
        .db
        .with_conn(|c| {
            Ok(email_server::agent::tokens::create_personal(
                c,
                "cli",
                &[email_server::agent::contract::Scope::MailRead],
                "cidr:160.79.104.10/32",
                1,
                email_server::db::now_unix(),
            )?
            .unwrap()
            .1)
        })
        .unwrap();
    let t0 = std::time::Instant::now();
    let mut hs = Vec::new();
    for _ in 0..8 {
        let (app, tok) = (app.clone(), tok.clone());
        hs.push(tokio::spawn(async move { mcp(&app, &tok).await.status }));
    }
    for h in hs {
        assert_eq!(h.await.unwrap(), StatusCode::OK);
    }
    assert!(
        t0.elapsed() >= Duration::from_millis(600),
        "8 calls of 300 ms with cap 4 need two rounds: {:?}",
        t0.elapsed()
    );
}
