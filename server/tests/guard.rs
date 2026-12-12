//! Request guard (`web/guard.rs`): Sec-Fetch-Site x method x mode matrix, the `Origin`
//! fallback, and the GitHub sign-in routes that depend on it.

mod common;

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::Db;
use email_server::sender::SenderRegistry;
use email_server::web::{AppState, router};
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

fn state() -> AppState {
    let cfg = "[server]\nauth_token_env = \"PATH\"\nbase_url = \"https://mail.test\"\n[gmail]\nusername = \"me@gmail.com\"\n[github]\nlogin_url = \"https://auth.test/login\"\n";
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

/// Status of a request; the raw `router` is used, so no header is added for us.
async fn status(method: &str, uri: &str, hs: &[(&str, &str)]) -> StatusCode {
    let st = state();
    let mut b = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::COOKIE, common::session_cookie(&st))
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    for (k, v) in hs {
        b = b.header(*k, *v);
    }
    let res = router(st)
        .oneshot(b.body(Body::empty()).unwrap())
        .await
        .unwrap();
    res.status()
}

const NAV: [(&str, &str); 2] = [
    ("sec-fetch-mode", "navigate"),
    ("sec-fetch-dest", "document"),
];
const CORS: [(&str, &str); 2] = [("sec-fetch-mode", "cors"), ("sec-fetch-dest", "empty")];

fn with<'a>(site: &'a str, rest: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
    let mut v = vec![("sec-fetch-site", site)];
    v.extend_from_slice(rest);
    v
}

#[tokio::test]
async fn matrix_site_method_mode() {
    // GET /sidebar is a plain authed fragment; POST /github/logout is a cheap mutation.
    for site in ["same-origin", "none"] {
        for (m, uri) in [("GET", "/sidebar"), ("POST", "/github/logout")] {
            for mode in [&NAV[..], &CORS[..]] {
                let s = status(m, uri, &with(site, mode)).await;
                assert!(s.is_success(), "{site} {m} {mode:?} -> {s}");
            }
        }
    }
    for site in ["cross-site", "same-site"] {
        // Top-level GET navigation passes; everything else is refused.
        assert_eq!(status("GET", "/sidebar", &with(site, &NAV)).await, 200);
        for (m, mode) in [
            ("GET", &CORS[..]),
            ("POST", &NAV[..]),
            ("POST", &CORS[..]),
            ("DELETE", &NAV[..]),
        ] {
            let uri = if m == "GET" {
                "/sidebar"
            } else {
                "/github/logout"
            };
            let s = status(m, uri, &with(site, mode)).await;
            assert_eq!(s, StatusCode::FORBIDDEN, "{site} {m} {mode:?}");
        }
        // GET without mode / dest (an `<img>`, a `fetch`) is not a navigation.
        assert_eq!(
            status("GET", "/sidebar", &with(site, &[])).await,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            status(
                "GET",
                "/sidebar",
                &with(site, &[("sec-fetch-mode", "navigate")])
            )
            .await,
            StatusCode::FORBIDDEN
        );
    }
}

#[tokio::test]
async fn header_absent_uses_origin_never_host() {
    assert_eq!(status("GET", "/sidebar", &[]).await, 200);
    assert_eq!(
        status("POST", "/github/logout", &[]).await,
        StatusCode::FORBIDDEN
    );
    let ok = [("origin", "https://mail.test")];
    assert_eq!(status("POST", "/github/logout", &ok).await, 204);
    for bad in [
        [("origin", "https://evil.test")],
        [("origin", "https://mail.test.evil.test")],
    ] {
        assert_eq!(
            status("POST", "/github/logout", &bad).await,
            StatusCode::FORBIDDEN
        );
    }
    // A matching `Host` is no substitute.
    let host = [("origin", "https://evil.test"), ("host", "evil.test")];
    assert_eq!(
        status("POST", "/github/logout", &host).await,
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn healthz_and_events_keep_working() {
    for site in ["cross-site", "same-site", "same-origin"] {
        assert_eq!(status("GET", "/healthz", &with(site, &CORS)).await, 200);
    }
    // A same-origin EventSource sends `Sec-Fetch-Site: same-origin`, mode cors, dest empty.
    let s = status("GET", "/events", &with("same-origin", &CORS)).await;
    assert_eq!(s, 200);
    assert_eq!(
        status("GET", "/events", &with("cross-site", &CORS)).await,
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn api_is_exempt_from_the_guard_but_cookies_do_not_authorise_it() {
    // Cookie sent (see `status`), every guard-refused shape: the guard lets them through and
    // auth answers 401 (cookies are ignored under /api/v1/), never a 403.
    for hs in [
        with("cross-site", &CORS),
        with("same-site", &NAV),
        vec![("origin", "https://evil.test")],
        vec![],
    ] {
        for (m, uri) in [("POST", "/api/v1/actions"), ("PUT", "/api/v1/device")] {
            assert_eq!(
                status(m, uri, &hs).await,
                StatusCode::UNAUTHORIZED,
                "{m} {uri} {hs:?}"
            );
        }
    }
    // Public API routes pass too; a look-alike prefix is not exempt.
    assert_eq!(
        status("POST", "/api/v1/pair", &with("cross-site", &CORS)).await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        status("POST", "/api/v10/actions", &with("cross-site", &CORS)).await,
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn github_login_is_post_only_and_callback_keeps_its_state() {
    // GET /github/login no longer exists; a cross-site POST never reaches it.
    assert_eq!(
        status("GET", "/github/login", &with("same-origin", &CORS)).await,
        StatusCode::METHOD_NOT_ALLOWED
    );
    assert_eq!(
        status("POST", "/github/login", &with("cross-site", &NAV)).await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        status("POST", "/github/login", &with("same-origin", &NAV)).await,
        StatusCode::SEE_OTHER
    );
    // The auth worker's self-submitting form: cross-site POST navigation to the callback only.
    let s = status("POST", "/github/callback", &with("cross-site", &NAV)).await;
    assert_eq!(s, StatusCode::SEE_OTHER, "reaches the handler");
    assert_eq!(
        status("POST", "/github/callback", &with("cross-site", &CORS)).await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        status("POST", "/github/logout", &with("cross-site", &NAV)).await,
        StatusCode::FORBIDDEN
    );
}
