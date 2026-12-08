//! Compose extras: send later, snippets, unsubscribe. In-memory DB, fake IMAP queue.

mod common;
use common::{cookie, router};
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

// ── Unsubscribe ──────────────────────────────────────────────────────────────

fn add_msg(state: &AppState, msgid: i64, thrid: i64, from: &str, headers: &[(&str, &str)]) {
    use email_server::db::Container;
    use email_server::db::threads::{NewMessage, upsert_message};
    state
        .db
        .with_conn(|conn| {
            let m = NewMessage {
                gm_msgid: msgid,
                gm_thrid: thrid,
                imap_uid: msgid as u32,
                message_id_header: format!("<m{msgid}@x>"),
                from_addr: from.into(),
                subject: format!("subject {msgid}"),
                body_text: "hello".into(),
                labels: vec!["\\Inbox".into()],
                received_at: 1_700_000_000 + msgid,
                headers: headers
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
                ..Default::default()
            };
            upsert_message(conn, &m, Container::Feed)?;
            Ok(())
        })
        .unwrap();
}

fn container_of(state: &AppState, thrid: i64) -> String {
    state
        .db
        .with_conn(|c| {
            Ok(email_server::db::threads::get_thread(c, thrid)?
                .unwrap()
                .container)
        })
        .unwrap()
}

#[tokio::test]
async fn unsubscribe_mailto_queues_mail_and_archives() {
    let c = ctx();
    add_msg(
        &c.state,
        1,
        10,
        "News <news@list.example>",
        &[(
            "list-unsubscribe",
            "<mailto:unsub@list.example?subject=remove%20me&body=bye%20now>, <http://insecure.example/u>",
        )],
    );
    let (st, html) = send(&c.app, get("/threads/10/unsubscribe"), false).await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        html.contains("Unsubscribe") && html.contains("data-unsub=\"10\""),
        "{html}"
    );
    let v = json(&send(&c.app, get("/threads/10/unsubscribe"), true).await.1);
    assert_eq!(v["method"], "mailto");

    let (st, body) = send(&c.app, form("POST", "/threads/10/unsubscribe", ""), true).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(json(&body)["method"], "mailto");
    assert_eq!(container_of(&c.state, 10), "done");

    let rows = c
        .state
        .db
        .with_conn(|conn| {
            let mut stmt = conn.prepare("SELECT id FROM outbox")?;
            let ids: Vec<String> = stmt
                .query_map([], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
            Ok(ids
                .iter()
                .map(|i| outbox::get(conn, i).unwrap().unwrap())
                .collect::<Vec<_>>())
        })
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].from_identity, "me@gmail.com");
    let p = json(&rows[0].payload_json);
    assert_eq!(p["to"][0], "unsub@list.example");
    assert_eq!(p["subject"], "remove me");
    assert_eq!(p["text"], "bye now");
    // Goes through the undo window, not out at once.
    assert!(rows[0].send_at >= now_unix() + outbox::UNDO_DELAY_SECS - 2);
}

#[tokio::test]
async fn unsubscribe_confirm_shows_target_and_caps_body() {
    let c = ctx();
    let long = "a".repeat(500);
    add_msg(
        &c.state,
        1,
        10,
        "News <news@list.example>",
        &[(
            "list-unsubscribe",
            &format!("<mailto:evil@attacker.example?subject=hello%20there&body={long}>"),
        )],
    );
    let v = json(&send(&c.app, get("/threads/10/unsubscribe"), true).await.1);
    assert_eq!(v["method"], "mailto");
    assert_eq!(v["to"], "evil@attacker.example");
    assert_eq!(v["subject"], "hello there");
    assert_eq!(v["body"].as_str().unwrap().chars().count(), 200);

    send(&c.app, form("POST", "/threads/10/unsubscribe", ""), true).await;
    let text = c
        .state
        .db
        .with_conn(|conn| {
            let p: String = conn.query_row("SELECT payload_json FROM outbox", [], |r| r.get(0))?;
            Ok(p)
        })
        .unwrap();
    assert_eq!(json(&text)["text"].as_str().unwrap().chars().count(), 200);

    add_msg(
        &c.state,
        2,
        20,
        "n@list.example",
        &[("list-unsubscribe", "<https://unsub.list.example/u?id=1>")],
    );
    let v = json(&send(&c.app, get("/threads/20/unsubscribe"), true).await.1);
    assert_eq!(v["host"], "unsub.list.example");
}

#[tokio::test]
async fn unsubscribe_link_returns_url_and_none_is_empty() {
    let c = ctx();
    add_msg(
        &c.state,
        1,
        10,
        "n@list.example",
        &[("list-unsubscribe", "<https://list.example/u?id=1>")],
    );
    let (st, body) = send(&c.app, form("POST", "/threads/10/unsubscribe", ""), true).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let v = json(&body);
    assert_eq!(v["method"], "link");
    assert_eq!(v["url"], "https://list.example/u?id=1");
    assert_eq!(container_of(&c.state, 10), "done");

    // No usable header: empty fragment, 400 on POST, thread untouched.
    add_msg(&c.state, 2, 20, "friend@x.com", &[]);
    let (st, html) = send(&c.app, get("/threads/20/unsubscribe"), false).await;
    assert_eq!(st, StatusCode::OK);
    assert!(html.trim().is_empty(), "{html}");
    let (st, html) = send(&c.app, form("POST", "/threads/20/unsubscribe", ""), false).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert!(html.contains("class=\"error\""));
    assert_eq!(container_of(&c.state, 20), "feed");
    assert_eq!(
        send(&c.app, form("POST", "/threads/99/unsubscribe", ""), false)
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    // My own newest message is skipped: the sender's header still counts.
    add_msg(
        &c.state,
        3,
        30,
        "n@list.example",
        &[("list-unsubscribe", "<https://list.example/u3>")],
    );
    add_msg(&c.state, 4, 30, "me@a.com", &[]);
    let v = json(&send(&c.app, get("/threads/30/unsubscribe"), true).await.1);
    assert_eq!(v["method"], "link");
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

#[tokio::test]
async fn failed_send_is_listed_and_discarded() {
    let c = ctx();
    let payload = serde_json::to_string(&email_server::sender::OutgoingEmail {
        to: vec!["z@x.com".into()],
        subject: "Broken".into(),
        ..Default::default()
    })
    .unwrap();
    let id = c
        .state
        .db
        .call(move |conn| {
            let id = outbox::enqueue(conn, "me@a.com", &payload, 10)?;
            outbox::mark_failed(conn, &id, "provider said no")?;
            Ok(id)
        })
        .await
        .unwrap();

    let (st, page) = send(&c.app, get("/outbox/scheduled"), false).await;
    assert_eq!(st, StatusCode::OK);
    assert!(page.contains("Send failed") && page.contains("provider said no"));
    assert!(page.contains("Broken") && page.contains(&id) && page.contains("sched-failed"));

    let uri = format!("/outbox/{id}/failed");
    let (st, page) = send(&c.app, form("DELETE", &uri, ""), false).await;
    assert_eq!(st, StatusCode::OK);
    assert!(!page.contains("provider said no"));
    let (st, _) = send(&c.app, form("DELETE", &uri, ""), false).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}
