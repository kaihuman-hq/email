//! v22 WP-B "reply under the thread": `GET /compose?thread=..&inline=1` renders the same
//! `form#compose` with class `inline` and no context card; without `inline` the page is unchanged.

mod common;
use common::{cookie, router};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db};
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
api_token_env = "X"
[[identities]]
email = "me@a.com"
name = "Me"
provider = "cf"
default = true
"#;

struct Ctx {
    app: Router,
    _rx: mpsc::Receiver<email_server::imap::ImapCommand>,
}

fn ctx() -> Ctx {
    let cfg = Arc::new(Config::from_toml_str(CFG).unwrap());
    let (ui_tx, _) = broadcast::channel(64);
    let (imap_tx, rx) = mpsc::channel(64);
    let state = AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    };
    for (id, c) in [(1, Container::NeedsAnswer), (2, Container::Waiting)] {
        state
            .db
            .with_conn(|conn| {
                let m = NewMessage {
                    gm_msgid: id,
                    gm_thrid: id,
                    imap_uid: id as u32,
                    message_id_header: format!("<m{id}@x>"),
                    from_addr: "a@x.com".into(),
                    subject: "hi".into(),
                    body_text: "hello".into(),
                    labels: vec!["\\Inbox".into()],
                    received_at: 1_700_000_000,
                    ..Default::default()
                };
                upsert_message(conn, &m, c)?;
                Ok(())
            })
            .unwrap();
    }
    Ctx {
        app: router(state),
        _rx: rx,
    }
}

async fn req(app: &Router, method: &str, uri: &str, body: &str) -> (StatusCode, String) {
    let r = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::COOKIE, cookie())
        .header("HX-Request", "true")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.clone().oneshot(r).await.unwrap();
    let st = res.status();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (st, String::from_utf8_lossy(&b).into_owned())
}

#[tokio::test]
async fn inline_reply_has_no_context_card_and_an_inline_form() {
    let c = ctx();
    let (st, h) = req(&c.app, "GET", "/compose?thread=1&inline=1", "").await;
    assert_eq!(st, StatusCode::OK, "{h}");
    assert!(h.contains(r#"id="compose""#), "{h}");
    assert!(h.contains(r#"class="pane-page inline""#), "{h}");
    assert!(!h.contains("data-reply-ctx"), "{h}");
    assert!(!h.contains("pane-head"), "{h}");
    // The rest of the reply form stays: mode switch, quote box, From, Cc / Bcc, files, send menu.
    for want in [
        "data-quote-box",
        r#"name="from""#,
        r#"name="cc""#,
        r#"name="bcc""#,
        r#"data-island="attachments""#,
        "data-full-editor",
        r#"name="thread" value="1""#,
    ] {
        assert!(h.contains(want), "{want}: {h}");
    }
}

#[tokio::test]
async fn without_inline_the_reply_page_is_unchanged() {
    let c = ctx();
    let (st, h) = req(&c.app, "GET", "/compose?thread=1", "").await;
    assert_eq!(st, StatusCode::OK, "{h}");
    assert!(h.contains(r#"class="pane-page""#), "{h}");
    assert!(
        h.contains("data-reply-ctx") && h.contains("pane-head"),
        "{h}"
    );
    assert!(!h.contains("data-full-editor"), "{h}");
    let (_, n) = req(&c.app, "GET", "/compose?inline=1", "").await;
    assert!(!n.contains("inline"), "new mail is never inline: {n}");
}

#[tokio::test]
async fn thread_view_ends_with_an_empty_reply_slot() {
    let c = ctx();
    let (st, h) = req(&c.app, "GET", "/threads/1", "").await;
    assert_eq!(st, StatusCode::OK, "{h}");
    let i = h.find(r#"<div id="reply-slot"></div>"#).expect("slot");
    assert!(
        i > h.find("unsub-slot").expect("unsub slot"),
        "slot is last in .thread-body"
    );
}

#[tokio::test]
async fn new_mail_form_can_be_bound_to_a_gmail_draft_key() {
    let c = ctx();
    let (_, h) = req(&c.app, "GET", "/compose?draft=new:42", "").await;
    assert!(h.contains(r#"name="draft" value="new:42""#), "{h}");
    for bad in [
        "/compose",
        "/compose?draft=x",
        "/compose?draft=new:a%22b",
        "/compose?draft=new:",
    ] {
        let (_, h) = req(&c.app, "GET", bad, "").await;
        assert!(!h.contains(r#"name="draft""#), "{bad}: {h}");
    }
}
