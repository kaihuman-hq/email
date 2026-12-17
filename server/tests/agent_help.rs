//! `/security/agents/help`: read-only how-to page for the Agent API (session needed, live values
//! only where safe, never a secret, links to and from the admin page).

mod common;
use common::router;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::Db;
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use http_body_util::BodyExt;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

fn state(extra: &str) -> AppState {
    let cfg = format!(
        "[server]\nauth_token_env = \"PATH\"\nbase_url = \"https://mail.example.test\"\n[gmail]\nusername = \"me@gmail.com\"\n{extra}"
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

async fn get(app: &axum::Router, cookie: &str, path: &str) -> (StatusCode, String, String) {
    let mut b = Request::get(path);
    if !cookie.is_empty() {
        b = b.header(header::COOKIE, cookie);
    }
    let res = app
        .clone()
        .oneshot(b.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let loc = res
        .headers()
        .get(header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (status, loc, String::from_utf8_lossy(&bytes).into_owned())
}

#[tokio::test]
async fn help_needs_a_session() {
    let app = router(state(""));
    let (s, loc, _) = get(&app, "", "/security/agents/help").await;
    assert_eq!((s, loc.as_str()), (StatusCode::SEE_OTHER, "/login"));
}

#[tokio::test]
async fn help_renders_live_values_and_no_secret() {
    let st = state("");
    let app = router(st);
    let c = cookie_for_test();
    let (s, _, b) = get(&app, &c, "/security/agents/help").await;
    assert_eq!(s, StatusCode::OK);
    // Live base URL builds the MCP URL; agents are off in this config.
    assert!(b.contains("https://mail.example.test/mcp"), "mcp url");
    assert!(b.contains("data-fact=\"enabled\"") && b.contains("data-state=\"off\""));
    // All five parts, copy blocks, env names, exit codes.
    for k in [
        "data-part=\"can\"",
        "data-part=\"claude\"",
        "data-part=\"cli\"",
        "data-part=\"review\"",
        "data-part=\"revoke\"",
    ] {
        assert!(b.contains(k), "missing {k}");
    }
    assert!(b.matches("data-copy").count() >= 3);
    for k in [
        "EMAIL_AGENT_URL",
        "EMAIL_AGENT_TOKEN_FILE",
        "email-agent whoami",
        "draft save",
        "request_send",
    ] {
        assert!(b.contains(k), "missing {k}");
    }
    // Links back to the admin page and to /security.
    assert!(b.contains("href=\"/security/agents\""));
    // No token shape, no client secret.
    assert!(!b.contains("kmp_"), "token prefix leaked");
    assert!(!b.contains("<script>"), "inline script");
    let (_, _, h) = get(&router(state("")), &c, "/security/agents/help").await;
    assert!(h.contains("<title>Agent access help</title>"));
}

#[tokio::test]
async fn help_shows_enabled_state_and_links_exist() {
    let st = state("[agent]\nenabled = true\nanthropic_cidrs = [\"160.79.104.0/21\"]\n");
    // The full router refuses agents without the proxy secret, so read the page module directly.
    let html = email_server::web::agent_help::view(&st.cfg).into_string();
    assert!(html.contains("data-state=\"on\""));
    assert!(html.contains("Anthropic ranges set"));
    let app = router(state(""));
    let (_, _, sec) = get(&app, &cookie_for_test(), "/security").await;
    assert!(sec.contains("/security/agents/help"), "link on /security");
    let (_, _, adm) = get(&app, &cookie_for_test(), "/security/agents").await;
    assert!(
        adm.contains("href=\"/security/agents/help\""),
        "link on admin"
    );
}

fn cookie_for_test() -> String {
    common::cookie_for("https://mail.example.test")
}
