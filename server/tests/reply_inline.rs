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
    assert!(h.contains(r#"class="pane-page cx inline""#), "{h}");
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
    assert!(h.contains(r#"class="pane-page cx""#), "{h}");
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

/// Compose redesign WP-1 (plan `docs/plans/compose-plan.md` 2.6): envelope / options / body / quote / foot.
#[tokio::test]
async fn reply_markup_follows_the_cx_contract() {
    let c = ctx();
    let (_, h) = req(&c.app, "GET", "/compose?thread=1", "").await;
    let at = |s: &str| h.find(s).unwrap_or_else(|| panic!("{s}: {h}"));
    // Order of the sheet's parts.
    let parts = [
        r#"class="reply-bar""#,
        r#"class="cx-env""#,
        r#"class="cx-opts""#,
        r#"class="cx-body""#,
        r#"class="cx-quote""#,
        r#"class="sheet-foot""#,
    ];
    for w in parts.windows(2) {
        assert!(at(w[0]) < at(w[1]), "{} before {}", w[0], w[1]);
    }
    // Quote seg lives in the quote card, before the quote box; reply bar keeps mode + intro.
    assert!(at("data-quote-choice") > at(r#"class="cx-quote""#), "{h}");
    assert!(at("data-quote-choice") < at("data-quote-box"), "{h}");
    assert!(at(r#"data-act="intro""#) < at(r#"class="cx-env""#), "{h}");
    assert!(
        h.contains("<details class=\"quote-box\" data-quote-box open>"),
        "{h}"
    );
    // Envelope: From chip, To with Cc / Bcc toggles, hidden-able Cc / Bcc rows, subject.
    for want in [
        r#"class="cx-from""#,
        r#"class="cx-via""#,
        "data-cx-hint",
        r#"class="row cx-to""#,
        r#"data-cx-show="cc""#,
        r#"data-cx-show="bcc""#,
        r#"class="row cx-cc""#,
        r#"class="row cx-bcc""#,
        r#"name="bcc" type="text""#,
        r#"class="row cx-subject""#,
        r#"name="remind_days""#,
        r#"title="Send  Ctrl/⌘ ↵""#,
        r#"class="cx-send""#,
        r#"class="cx-status""#,
        r#"class="cx-keys"#,
        "wrote · ",
    ] {
        assert!(h.contains(want), "{want}: {h}");
    }
    // Body field holds the textarea and the files, in that order.
    assert!(at(r#"class="cx-body""#) < at(r#"data-island="composer"></textarea>"#));
    assert!(at(r#"data-island="composer"></textarea>"#) < at(r#"data-island="attachments""#));
    assert!(at(r#"data-island="attachments""#) < at(r#"class="cx-quote""#));
    assert!(
        !h.contains("data-cx-details"),
        "details toggle only inline: {h}"
    );
}

#[tokio::test]
async fn inline_reply_has_a_details_toggle_and_a_closed_quote() {
    let c = ctx();
    let (_, h) = req(&c.app, "GET", "/compose?thread=1&inline=1", "").await;
    assert!(h.contains("data-cx-details"), "{h}");
    assert!(h.contains(r#"aria-expanded="false""#), "{h}");
    assert!(
        h.contains("<details class=\"quote-box\" data-quote-box>"),
        "{h}"
    );
}

#[tokio::test]
async fn new_mail_has_no_quote_card_and_keeps_the_separate_hooks() {
    let c = ctx();
    let (_, h) = req(&c.app, "GET", "/compose", "").await;
    assert!(h.contains(r#"class="cx-env""#), "{h}");
    assert!(!h.contains("cx-quote") && !h.contains("reply-bar"), "{h}");
    assert!(!h.contains(r#"name="remind_days""#), "{h}");
    let to = h.find(r#"class="row cx-to""#).unwrap();
    let sep = h.find("data-separate>").unwrap();
    let subj = h.find(r#"class="row cx-subject""#).unwrap();
    assert!(to < sep && sep < subj, "{h}");
    assert!(h.contains("data-separate-hint"), "{h}");
}
