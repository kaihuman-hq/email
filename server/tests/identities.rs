//! Sending addresses page (`GET /identities`). In-memory DB, fake IMAP queue.

mod common;
use common::router;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::Db;
use email_server::imap::ImapCommand;
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use http_body_util::BodyExt;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

const CFG: &str = r#"
[server]
auth_token_env = "PATH"
[gmail]
username = "me@gmail.com"
[providers.cf]
type = "cloudflare"
account_id = "a"
api_token_env = "PATH"
[providers.rs]
type = "resend"
api_key_env = "NOPE_UNSET_KEY"
[[identities]]
email = "me@a.com"
name = "Me"
provider = "cf"
default = true
signature = "Seed sig"
[[identities]]
email = "b@a.com"
name = "Bee"
provider = "rs"
"#;

struct Ctx {
    app: Router,
    #[allow(dead_code)]
    imap_rx: mpsc::Receiver<ImapCommand>,
}

fn ctx() -> Ctx {
    let cfg = Arc::new(Config::from_toml_str(CFG).unwrap());
    let (ui_tx, _) = broadcast::channel(64);
    let (imap_tx, imap_rx) = mpsc::channel(64);
    let state = AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    };
    Ctx {
        app: router(state),
        imap_rx,
    }
}

fn cookie() -> String {
    let hex: String = std::env::var("PATH")
        .unwrap()
        .bytes()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("mail_session={hex}")
}

async fn send(app: &Router, mut req: Request<Body>, json: bool) -> (StatusCode, String) {
    req.headers_mut()
        .insert(header::COOKIE, cookie().parse().unwrap());
    if json {
        req.headers_mut()
            .insert(header::ACCEPT, "application/json".parse().unwrap());
    }
    let res = app.clone().oneshot(req).await.unwrap();
    let st = res.status();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (st, String::from_utf8_lossy(&body).into_owned())
}

fn get(uri: &str) -> Request<Body> {
    Request::get(uri).body(Body::empty()).unwrap()
}

// ── Sending addresses ────────────────────────────────────────────────────────

#[tokio::test]
async fn identities_page_lists_identities_without_secret_values() {
    let c = ctx();
    let (st, html) = send(&c.app, get("/identities"), false).await;
    assert_eq!(st, StatusCode::OK);
    for want in [
        "me@gmail.com",
        "me@a.com",
        "b@a.com",
        "Cloudflare",
        "Resend",
        "Gmail",
        "NOPE_UNSET_KEY",
        "fly secrets set -a kaihuman-email",
        "EMAIL_CONFIG_TOML",
        "[[identities]]",
        "default_identity = false",
    ] {
        assert!(html.contains(want), "missing {want}: {html}");
    }
    // PATH is set (yes), NOPE_UNSET_KEY is not (no); only names are shown.
    assert!(
        html.contains("data-env=\"PATH\" data-set=\"yes\""),
        "{html}"
    );
    assert!(
        html.contains("data-env=\"NOPE_UNSET_KEY\" data-set=\"no\""),
        "{html}"
    );
    let secret = std::env::var("PATH").unwrap();
    assert!(!html.contains(&secret), "env value leaked");
    // The generated snippet omits the implicit Gmail provider and identity.
    let snippet = html.split("data-snippet=\"current\"").nth(1).unwrap();
    let snippet = snippet.split("</pre>").next().unwrap();
    assert!(snippet.contains("[providers.cf]") && snippet.contains("[providers.rs]"));
    assert!(!snippet.contains("[providers.gmail]"), "{snippet}");
    assert!(
        !snippet.contains("email = &quot;me@gmail.com&quot;"),
        "{snippet}"
    );
    assert!(snippet.contains("email = &quot;b@a.com&quot;"), "{snippet}");
    assert!(
        !snippet.contains("default = true"),
        "Gmail is the default: {snippet}"
    );
}

#[tokio::test]
async fn identities_page_marks_default_and_signature() {
    let c = ctx();
    let html = send(&c.app, get("/identities"), false).await.1;
    // Gmail identity is the default (apply_gmail_defaults); me@a.com has a seeded signature.
    assert!(
        html.contains("data-addr=\"me@gmail.com\" data-default=\"yes\""),
        "{html}"
    );
    assert!(
        html.contains("data-addr=\"me@a.com\" data-default=\"no\" data-signature=\"yes\""),
        "{html}"
    );
    assert!(
        html.contains("data-addr=\"b@a.com\" data-default=\"no\" data-signature=\"no\""),
        "{html}"
    );
}
