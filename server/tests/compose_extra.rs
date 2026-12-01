//! Compose extras: send later, snippets, unsubscribe. In-memory DB, fake IMAP queue.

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
use email_server::web::{AppState, router};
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

// ── Send later ───────────────────────────────────────────────────────────────

#[tokio::test]
async fn send_later_schedules_lists_sends_now_and_cancels() {
    let c = ctx();
    let at = now_unix() + 3 * 3600;
    let body = format!("to=a%40x.com&subject=Hello&body=hi&send_at={at}");
    let (st, html) = send(&c.app, form("POST", "/send", &body), false).await;
    assert_eq!(st, StatusCode::OK, "{html}");
    assert!(html.contains("Scheduled for"), "{html}");
    assert!(!html.contains("undo-toast"), "{html}");
    assert!(html.contains(&format!("data-ts=\"{at}\"")), "{html}");

    // A normal send is not listed.
    let (st, _) = send(
        &c.app,
        form("POST", "/send", "to=b%40x.com&subject=Now&body=hi"),
        false,
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, body) = send(&c.app, get("/outbox/scheduled"), true).await;
    assert_eq!(st, StatusCode::OK);
    let v = json(&body);
    assert_eq!(v.as_array().unwrap().len(), 1, "{body}");
    assert_eq!(v[0]["subject"], "Hello");
    assert_eq!(v[0]["to"][0], "a@x.com");
    assert_eq!(v[0]["send_at"], at);
    let id = v[0]["id"].as_str().unwrap().to_string();

    let (st, page) = send(&c.app, get("/outbox/scheduled"), false).await;
    assert_eq!(st, StatusCode::OK);
    assert!(page.contains("a@x.com") && page.contains("Hello") && page.contains("data-ts"));
    assert!(page.contains(&id));

    // Cancel through the existing undo route.
    let (st, _) = send(&c.app, form("DELETE", &format!("/outbox/{id}"), ""), false).await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        json(&send(&c.app, get("/outbox/scheduled"), true).await.1)
            .as_array()
            .unwrap()
            .is_empty()
    );

    // Send now makes a row due.
    let at2 = now_unix() + 86_400;
    let body = format!("to=a%40x.com&subject=Two&body=hi&send_at={at2}");
    send(&c.app, form("POST", "/send", &body), false).await;
    let v = json(&send(&c.app, get("/outbox/scheduled"), true).await.1);
    let id2 = v[0]["id"].as_str().unwrap().to_string();
    let (st, _) = send(
        &c.app,
        form("POST", &format!("/outbox/{id2}/send-now"), ""),
        false,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let row = c
        .state
        .db
        .with_conn(|conn| outbox::get(conn, &id2))
        .unwrap()
        .unwrap();
    assert!(row.send_at <= now_unix());
    let (st, _) = send(
        &c.app,
        form("POST", &format!("/outbox/{id2}/send-now"), ""),
        false,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn send_later_rejects_far_future_and_keeps_undo_for_near_times() {
    let c = ctx();
    let far = now_unix() + 366 * 86_400;
    let body = format!("to=a%40x.com&body=hi&send_at={far}");
    assert_eq!(
        send(&c.app, form("POST", "/send", &body), false).await.0,
        StatusCode::BAD_REQUEST
    );
    // The compose form always posts the field; empty means now.
    let (st, html) = send(
        &c.app,
        form("POST", "/send", "to=a%40x.com&body=hi&send_at="),
        false,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{html}");
    assert!(html.contains("undo-toast"), "{html}");
    // Within the undo window: normal toast.
    let body = format!("to=a%40x.com&body=hi&send_at={}", now_unix() + 3);
    let (st, html) = send(&c.app, form("POST", "/send", &body), false).await;
    assert_eq!(st, StatusCode::OK);
    assert!(html.contains("undo-toast"), "{html}");
}

// ── Snippets ─────────────────────────────────────────────────────────────────

#[tokio::test]
async fn snippets_crud_validation_and_pages() {
    let c = ctx();
    assert!(
        json(&send(&c.app, get("/snippets"), true).await.1)
            .as_array()
            .unwrap()
            .is_empty()
    );
    let (st, _) = send(
        &c.app,
        form(
            "POST",
            "/snippets",
            "name=Thanks&body=Thanks%2C+%7Bfirst%7D%21",
        ),
        false,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    // Upsert replaces the body; names are lowercased.
    send(
        &c.app,
        form(
            "POST",
            "/snippets",
            "name=thanks&body=Thank+you%2C+%7Bfirst%7D%21",
        ),
        false,
    )
    .await;
    send(
        &c.app,
        form("POST", "/snippets", "name=sig&body=--%0AMe"),
        false,
    )
    .await;
    let v = json(&send(&c.app, get("/snippets"), true).await.1);
    assert_eq!(v.as_array().unwrap().len(), 2, "{v}");
    assert_eq!(v[0]["name"], "sig");
    assert_eq!(v[1]["name"], "thanks");
    assert_eq!(v[1]["body"], "Thank you, {first}!");

    let (st, page) = send(&c.app, get("/snippets"), false).await;
    assert_eq!(st, StatusCode::OK);
    assert!(page.contains("thanks") && page.contains("hx-delete=\"/snippets/thanks\""));

    for bad in [
        "name=&body=x".to_string(),
        "name=Bad+Name&body=x".to_string(),
        "name=a%3Bb&body=x".to_string(),
        format!("name={}&body=x", "a".repeat(33)),
        "name=ok&body=".to_string(),
        format!("name=ok&body={}", "x".repeat(8 * 1024 + 1)),
    ] {
        let (st, body) = send(&c.app, form("POST", "/snippets", &bad), false).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{bad:.60}: {body}");
        assert!(body.contains("class=\"error\""));
    }
    // Exactly 8 KiB is fine.
    let ok = format!("name=big&body={}", "x".repeat(8 * 1024));
    assert_eq!(
        send(&c.app, form("POST", "/snippets", &ok), false).await.0,
        StatusCode::OK
    );

    let (st, _) = send(&c.app, form("DELETE", "/snippets/thanks", ""), false).await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = send(&c.app, form("DELETE", "/snippets/thanks", ""), false).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(
        json(&send(&c.app, get("/snippets"), true).await.1)
            .as_array()
            .unwrap()
            .len(),
        2
    );
}
