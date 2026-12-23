//! Security headers (`web/headers.rs`, round 3 B3 / D8).

mod common;

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, header};
use email_server::config::Config;
use email_server::db::Db;
use email_server::sender::SenderRegistry;
use email_server::web::{AppState, router};
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: https:; connect-src 'self'; worker-src 'self'; manifest-src 'self'; font-src 'self'; frame-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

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

async fn get(base: &str, uri: &str, authed: bool) -> axum::http::HeaderMap {
    let st = state(base);
    let mut b = Request::builder().uri(uri);
    if authed {
        b = b.header(header::COOKIE, common::session_cookie(&st));
    }
    router(st)
        .oneshot(b.body(Body::empty()).unwrap())
        .await
        .unwrap()
        .headers()
        .clone()
}

fn h<'a>(m: &'a axum::http::HeaderMap, k: &str) -> Option<&'a str> {
    m.get(k).and_then(|v| v.to_str().ok())
}

#[tokio::test]
async fn app_responses_carry_security_headers() {
    for (uri, authed) in [("/", true), ("/sidebar", true), ("/login", false)] {
        let m = get("https://mail.test", uri, authed).await;
        assert_eq!(h(&m, "content-security-policy"), Some(CSP), "{uri}");
        assert_eq!(h(&m, "x-content-type-options"), Some("nosniff"));
        assert_eq!(h(&m, "referrer-policy"), Some("no-referrer"));
        assert_eq!(h(&m, "cross-origin-opener-policy"), Some("same-origin"));
        assert_eq!(h(&m, "cache-control"), Some("no-store"), "{uri}");
        assert!(
            h(&m, "strict-transport-security")
                .unwrap()
                .contains("max-age=")
        );
    }
}

#[tokio::test]
async fn hsts_only_for_https_base_url() {
    let m = get("http://localhost:8080", "/", true).await;
    assert!(m.get("strict-transport-security").is_none());
    assert!(m.get("content-security-policy").is_some());
}

#[tokio::test]
async fn static_assets_are_not_no_store() {
    for uri in ["/sw.js", "/assets/app.js", "/favicon.svg"] {
        let m = get("https://mail.test", uri, true).await;
        assert_ne!(h(&m, "cache-control"), Some("no-store"), "{uri}");
        assert_eq!(h(&m, "x-content-type-options"), Some("nosniff"), "{uri}");
    }
}

/// Fixed-name entry files are revalidated (served only with a web build; the policy itself is
/// checked without one).
#[tokio::test]
async fn app_bundle_is_revalidated() {
    assert_eq!(
        email_server::web::asset_cache_control("assets/app.js"),
        "no-cache"
    );
    if email_server::web::Assets::get("assets/app.js").is_none() {
        return;
    }
    let m = get("https://mail.test", "/assets/app.js", true).await;
    assert_eq!(h(&m, "cache-control"), Some("no-cache"));
}

/// v21: lazy chunks (`assets/c/<name>-<hash>.js|css`) are cached for good (skipped without a web build).
#[tokio::test]
async fn hashed_chunks_are_immutable() {
    let Some(chunk) = email_server::web::Assets::iter().find(|p| p.starts_with("assets/c/")) else {
        return;
    };
    let m = get("https://mail.test", &format!("/{chunk}"), true).await;
    assert_eq!(
        h(&m, "cache-control"),
        Some("public, max-age=31536000, immutable"),
        "{chunk}"
    );
}

/// `no-cache` assets carry an ETag and answer a matching `If-None-Match` with 304 (no body again).
#[tokio::test]
async fn app_bundle_revalidates_with_etag() {
    let m = get("https://mail.test", "/assets/app.js", true).await;
    let Some(tag) = h(&m, "etag").map(str::to_string) else {
        assert!(
            email_server::web::Assets::get("assets/app.js").is_none(),
            "app.js without ETag"
        );
        return;
    };
    let st = state("https://mail.test");
    let res = router(st.clone())
        .oneshot(
            Request::builder()
                .uri("/assets/app.js")
                .header(header::COOKIE, common::session_cookie(&st))
                .header(header::IF_NONE_MATCH, &tag)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), axum::http::StatusCode::NOT_MODIFIED);
    assert_eq!(h(res.headers(), "etag"), Some(tag.as_str()));
}

/// Deploy skew: answers carry the embedded web build's id (none without a web build, as in a
/// cargo-only CI job); static files do not.
#[tokio::test]
async fn app_answers_carry_the_build_id() {
    let id = email_server::web::build_id();
    let m = get("https://mail.test", "/sidebar", true).await;
    if id.is_empty() {
        assert!(m.get("x-app-build").is_none());
    } else {
        assert_eq!(id.len(), 16);
        assert_eq!(h(&m, "x-app-build"), Some(id));
    }
    let m = get("https://mail.test", "/sw.js", true).await;
    assert!(m.get("x-app-build").is_none());
}
