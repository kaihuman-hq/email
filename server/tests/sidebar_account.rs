//! Brand desktop chrome: the sidebar ends with the account block (name, address, initials).

mod common;
use common::router;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, header};
use email_server::config::Config;
use email_server::db::Db;
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use http_body_util::BodyExt;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

async fn sidebar(toml: &str) -> String {
    let cfg = Arc::new(Config::from_toml_str(toml).unwrap());
    let (ui_tx, _) = broadcast::channel(8);
    let (imap_tx, imap_rx) = mpsc::channel(8);
    std::mem::forget(imap_rx);
    let state = AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    };
    let req = Request::get("/sidebar")
        .header(header::COOKIE, common::cookie())
        .header("hx-request", "true")
        .body(Body::empty())
        .unwrap();
    let res = router(state).oneshot(req).await.unwrap();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8_lossy(&body).into_owned()
}

#[tokio::test]
async fn sidebar_ends_with_the_account_of_the_default_identity() {
    let h = sidebar(
        "[server]\nauth_token_env = \"PATH\"\n[gmail]\nusername = \"sam@mail.example\"\n\
         [[identities]]\nemail = \"sam@mail.example\"\nname = \"Sam Example\"\nprovider = \"gmail\"\n",
    )
    .await;
    let at = h.find(r#"class="side-account""#).expect("account block");
    let acct = &h[at..];
    assert!(
        acct.contains("Sam Example") && acct.contains("sam@mail.example"),
        "{acct}"
    );
    assert!(acct.contains(">SE<"), "initials: {acct}");
}

#[tokio::test]
async fn account_without_a_name_shows_the_address_part() {
    let h = sidebar("[server]\nauth_token_env = \"PATH\"\n[gmail]\nusername = \"me@gmail.com\"\n")
        .await;
    let at = h.find(r#"class="side-account""#).expect("account block");
    let acct = &h[at..];
    assert!(
        acct.contains(">me<") && acct.contains("me@gmail.com"),
        "{acct}"
    );
    assert!(acct.contains(">M<"), "initial: {acct}");
}
