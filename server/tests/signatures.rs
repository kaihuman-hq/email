//! Signatures per identity: storage, routes, outgoing mail. In-memory DB, fake IMAP queue.

mod common;
use common::router;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::Db;
use email_server::db::now_unix;
use email_server::db::outbox;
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
api_token_env = "X"
[[identities]]
email = "me@a.com"
name = "Me"
provider = "cf"
default = true
signature = "Seed sig"
[[identities]]
email = "b@a.com"
provider = "cf"
"#;

struct Ctx {
    app: Router,
    state: AppState,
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
        app: router(state.clone()),
        state,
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

fn form(method: &str, uri: &str, body: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn json(body: &str) -> serde_json::Value {
    serde_json::from_str(body).unwrap_or_else(|e| panic!("{e}: {body}"))
}

// ── Signatures ───────────────────────────────────────────────────────────────

#[tokio::test]
async fn signatures_list_save_validate_and_page() {
    let c = ctx();
    let v = json(&send(&c.app, get("/signatures"), true).await.1);
    let a = v.as_array().unwrap();
    assert_eq!(a.len(), 3, "{v}"); // gmail identity + two configured
    let me = a.iter().find(|x| x["address"] == "me@a.com").unwrap();
    assert_eq!(me["body"], "Seed sig");
    assert_eq!(
        (me["on_new"].clone(), me["on_reply"].clone()),
        (true.into(), true.into())
    );
    // Save: checkbox fields present = on, absent = off.
    let (st, _) = send(
        &c.app,
        form(
            "POST",
            "/signatures",
            "address=me%40a.com&body=%2A%2AMe%2A%2A&on_new=1",
        ),
        false,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let v = json(&send(&c.app, get("/signatures"), true).await.1);
    let me = v
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["address"] == "me@a.com")
        .unwrap()
        .clone();
    assert_eq!(me["body"], "**Me**");
    assert_eq!(
        (me["on_new"].clone(), me["on_reply"].clone()),
        (true.into(), false.into())
    );
    // Unknown identity and oversized body are rejected.
    let (st, _) = send(
        &c.app,
        form("POST", "/signatures", "address=x%40y.com&body=hi"),
        false,
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let big = "x".repeat(3000);
    let (st, _) = send(
        &c.app,
        form(
            "POST",
            "/signatures",
            &format!("address=me%40a.com&body={big}"),
        ),
        false,
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    // Page and live preview.
    let (st, html) = send(&c.app, get("/signatures"), false).await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        html.contains("me@a.com") && html.contains("b@a.com"),
        "{html}"
    );
    let (st, html) = send(
        &c.app,
        form("POST", "/signatures/preview", "body=%2A%2Ahi%2A%2A"),
        false,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(html.contains("<strong>hi</strong>"), "{html}");
}

#[tokio::test]
async fn send_renders_signature_in_both_parts() {
    let c = ctx();
    let body = "to=a%40x.com&subject=Hi&body=Hello%0A%0A--+%0A%2A%2AMe%2A%2A%0A";
    let (st, html) = send(&c.app, form("POST", "/send", body), false).await;
    assert_eq!(st, StatusCode::OK, "{html}");
    let rows = c
        .state
        .db
        .call(|c| outbox::list_scheduled(c, now_unix() + 3600))
        .await
        .unwrap();
    let _ = rows;
    let payload: String = c
        .state
        .db
        .call(|c| {
            Ok(c.query_row("SELECT payload_json FROM outbox", [], |r| {
                r.get::<_, String>(0)
            })?)
        })
        .await
        .unwrap();
    let v = json(&payload);
    assert!(v["text"].as_str().unwrap().contains("\n-- \n**Me**"), "{v}");
    assert!(
        v["html"]
            .as_str()
            .unwrap()
            .contains("<div class=\"signature\">-- <br>\n<strong>Me</strong>"),
        "{v}"
    );
}

// ── Markdown sanitizing (sec C1) ─────────────────────────────────────────────

/// Markdown with raw HTML and a `javascript:` link, URL-encoded for a form body.
const HOSTILE: &str = "Hi+%3Cimg+src%3Dx+onerror%3Dalert%281%29%3E+%3Cscript%3Ealert%282%29%3C%2Fscript%3E+%5Bclick%5D%28javascript%3Aalert%283%29%29+%5Bok%5D%28https%3A%2F%2Fex.example%2F%29";

fn assert_clean(html: &str) {
    let l = html.to_ascii_lowercase();
    assert!(!l.contains("<img"), "{html}");
    assert!(!l.contains("onerror"), "{html}");
    assert!(!l.contains("<script"), "{html}");
    assert!(!l.contains("javascript:"), "{html}");
}

#[tokio::test]
async fn signature_preview_and_page_strip_active_content() {
    let c = ctx();
    let (st, html) = send(
        &c.app,
        form("POST", "/signatures/preview", &format!("body={HOSTILE}")),
        false,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_clean(&html);
    assert!(html.contains("href=\"https://ex.example/\""), "{html}");
    assert!(html.contains("click"), "{html}");
    let (st, _) = send(
        &c.app,
        form(
            "POST",
            "/signatures",
            &format!("address=me%40a.com&body={HOSTILE}&on_new=1"),
        ),
        false,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, html) = send(&c.app, get("/signatures"), false).await;
    assert_eq!(st, StatusCode::OK);
    // The editor shows the source escaped; nothing executable reaches the page.
    assert!(!html.contains("<img src=x"), "{html}");
    assert!(!html.contains("<script>alert(2)"), "{html}");
    assert!(!html.contains("href=\"javascript:"), "{html}");
}

#[tokio::test]
async fn outgoing_html_strips_active_content() {
    let c = ctx();
    let body = format!("to=a%40x.com&subject=Hi&body=Hello+{HOSTILE}%0A%0A--+%0A{HOSTILE}%0A");
    let (st, html) = send(&c.app, form("POST", "/send", &body), false).await;
    assert_eq!(st, StatusCode::OK, "{html}");
    let payload: String = c
        .state
        .db
        .call(|c| {
            Ok(c.query_row("SELECT payload_json FROM outbox", [], |r| {
                r.get::<_, String>(0)
            })?)
        })
        .await
        .unwrap();
    let v = json(&payload);
    let out = v["html"].as_str().unwrap();
    assert_clean(out);
    assert!(out.contains("<div class=\"signature\">-- <br>"), "{out}");
    assert!(out.contains("href=\"https://ex.example/\""), "{out}");
    // Built MIME: decode the HTML part of what goes on the wire.
    let email: email_server::sender::OutgoingEmail = serde_json::from_str(&payload).unwrap();
    let mime = email_server::sender::build_mime(&email);
    let msg = mail_parser::MessageParser::default().parse(&mime).unwrap();
    let wire = msg.body_html(0).unwrap();
    assert_clean(&wire);
    assert!(wire.contains("class=\"signature\""), "{wire}");
}
