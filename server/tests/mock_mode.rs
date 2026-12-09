//! Mock mode (demo example only) skips the login; the real router never does.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::Db;
use email_server::sender::SenderRegistry;
use email_server::web::{AppState, mock, router};
use http_body_util::BodyExt;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

const CFG: &str = r#"
[server]
auth_token_env = "PATH"
[gmail]
username = "me@example.com"
"#;

fn state(extra: &str) -> anyhow::Result<AppState> {
    let cfg = Arc::new(Config::from_toml_str(&format!("{CFG}{extra}"))?);
    let (ui_tx, _) = broadcast::channel(4);
    let (imap_tx, _) = mpsc::channel(4);
    Ok(AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory()?,
        ui_tx,
        imap_tx,
    })
}

async fn get(app: &Router, uri: &str) -> (StatusCode, String, Option<String>) {
    let res = app
        .clone()
        .oneshot(Request::get(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let st = res.status();
    let loc = res
        .headers()
        .get(header::LOCATION)
        .map(|v| v.to_str().unwrap().to_string());
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (st, String::from_utf8_lossy(&body).into_owned(), loc)
}

#[tokio::test]
async fn real_router_still_requires_auth() {
    let app = router(state("").unwrap());
    for uri in [
        "/containers/screener",
        "/snippets",
        "/overview",
        "/search?q=x",
    ] {
        let (st, _, loc) = get(&app, uri).await;
        assert_eq!(st, StatusCode::SEE_OTHER, "{uri}");
        assert_eq!(loc.as_deref(), Some("/login"), "{uri}");
    }
    let (st, body, _) = get(&app, "/login").await;
    assert_eq!(st, StatusCode::OK);
    assert!(!body.contains("mock-badge"));
}

#[test]
fn config_cannot_turn_mock_on() {
    for extra in [
        "mock = true\n",
        "[demo]\nmock = true\n",
        "[mock]\nenabled = true\n",
    ] {
        assert!(state(extra).is_err(), "config accepted {extra:?}");
    }
    let s = state("").unwrap();
    assert!(s.cfg.auth_token().is_ok());
}

#[tokio::test]
async fn mock_router_serves_without_login_and_marks_pages() {
    let app = mock::router(state("").unwrap());
    let (st, body, _) = get(&app, "/containers/screener").await;
    assert_eq!(st, StatusCode::OK);
    assert!(!body.contains("mock-badge"), "fragment got the badge");
    let (st, _, loc) = get(&app, "/login").await;
    assert_eq!(st, StatusCode::SEE_OTHER);
    assert_eq!(loc.as_deref(), Some("/"));
    let (st, body, _) = get(&app, "/").await;
    assert_eq!(st, StatusCode::OK);
    assert!(body.contains("mock-badge"), "shell lacks badge");
}

#[tokio::test]
async fn calendar_serves_in_mock_mode_and_never_points_at_a_mock_google() {
    let extra = "[calendar]\nenabled = true\npublic_origin = \"http://127.0.0.1:8099\"\n";
    let app = mock::router(state(extra).unwrap());
    let (st, body, _) = get(&app, "/calendar").await;
    assert_eq!(st, StatusCode::OK);
    assert!(body.contains("id=\"calendar\""), "no section#calendar");
    // The `email` binary's config has only the real Google endpoints unless the owner overrides
    // them; no key or env switch can enable the demo's fake API.
    let cfg = state(extra).unwrap().cfg;
    assert!(
        cfg.calendar
            .api_base
            .starts_with("https://www.googleapis.com/")
    );
    assert!(
        cfg.calendar
            .token_url
            .starts_with("https://oauth2.googleapis.com/")
    );
    assert!(state("[calendar]\nmock = true\n").is_err());
}

/// Regression (`g k` did nothing in production): an edge / browser copy of a fixed-name bundle must
/// not outlive a deploy. `app.css` carries a content hash; `app.js` must not (v21: lazy chunks import
/// `../app.js`, another URL would run a second app) and is revalidated (`no-cache`, tests/headers.rs).
#[tokio::test]
async fn shell_links_versioned_bundles() {
    let app = mock::router(state("").unwrap());
    let (_, body, _) = get(&app, "/").await;
    if email_server::web::Assets::get("index.html").is_some() {
        assert!(body.contains(r#"src="/assets/app.js""#), "{body}");
        assert!(body.contains("/assets/app.css?v="), "{body}");
    }
}
