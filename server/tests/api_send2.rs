//! Mobile v2 (WP-S3 part C): `POST /api/v1/send` fields `forward` / `send_at` / `after` /
//! `project` / `resend_of`, `PUT /api/v1/device` `scope`, `GET /api/v1/search?gmail=1` and
//! `GET /api/v1/config`.

mod common;
use common::router;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db, now_unix, outbox, outbox_attachments, projects};
use email_server::imap::ImapCommand;
use email_server::sender::{OutgoingEmail, SenderRegistry};
use email_server::web::AppState;
use http_body_util::BodyExt;
use mail_builder::MessageBuilder;
use serde_json::{Value, json};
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
}

fn original() -> Vec<u8> {
    MessageBuilder::new()
        .from("a@x.com")
        .to("me@a.com")
        .subject("hi")
        .text_body("hello")
        .attachment("image/png", "pic.png", b"\x89PNG\r\n\x1a\nfake".to_vec())
        .attachment("application/pdf", "doc.pdf", b"%PDF-1.4\n".to_vec())
        .write_to_vec()
        .unwrap()
}

/// Thread 1 (needs-answer, with files) and a fake IMAP worker that answers `FetchRaw` with
/// [`original`] and `SearchRaw` with threads 1 and 99 (99 is not stored), or errors.
fn ctx(imap_ok: bool) -> Ctx {
    let cfg = Arc::new(Config::from_toml_str(CFG).unwrap());
    let (ui_tx, _) = broadcast::channel(64);
    let (imap_tx, mut rx) = mpsc::channel(64);
    tokio::spawn(async move {
        while let Some(cmd) = rx.recv().await {
            match cmd {
                ImapCommand::FetchRaw { ack, .. } => {
                    let _ = ack.send(if imap_ok {
                        Ok(original())
                    } else {
                        Err("imap offline".into())
                    });
                }
                ImapCommand::SearchRaw { ack, .. } => {
                    let _ = ack.send(if imap_ok {
                        Ok(vec![1, 99])
                    } else {
                        Err("imap offline".into())
                    });
                }
                _ => {}
            }
        }
    });
    let state = AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    };
    state
        .db
        .with_conn(|conn| {
            let m = NewMessage {
                gm_msgid: 1,
                gm_thrid: 1,
                imap_uid: 1,
                message_id_header: "<m1@x>".into(),
                from_addr: "a@x.com".into(),
                subject: "hi".into(),
                body_text: "hello".into(),
                has_attachments: true,
                labels: vec!["\\Inbox".into()],
                received_at: 1_700_000_000,
                ..Default::default()
            };
            upsert_message(conn, &m, Container::NeedsAnswer)?;
            Ok(())
        })
        .unwrap();
    Ctx {
        app: router(state.clone()),
        state,
    }
}

async fn call(app: &Router, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let r = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::AUTHORIZATION, common::bearer())
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.map(|b| b.to_string()).unwrap_or_default()))
        .unwrap();
    let res = app.clone().oneshot(r).await.unwrap();
    let st = res.status();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (st, serde_json::from_slice(&b).unwrap_or(Value::Null))
}

fn mail(mode: &str) -> Value {
    let mut v = json!({"from":"me@a.com","to":["b@y.com"],"subject":"s","body":"ok",
           "mode":mode,"quote":"below","tzo":-60});
    if mode != "new" {
        v["thread"] = json!("1");
    }
    v
}

fn set_after_pref(s: &AppState, v: &str) {
    s.db.with_conn(|conn| {
        let m = json!({ "after_send": v });
        email_server::db::prefs::update(conn, m.as_object().unwrap()).unwrap();
        Ok(())
    })
    .unwrap();
}

fn container(s: &AppState) -> String {
    s.db.with_conn(|c| {
        Ok(c.query_row(
            "SELECT container FROM threads WHERE gm_thrid = 1",
            [],
            |r| r.get(0),
        )?)
    })
    .unwrap()
}

fn outbox_count(s: &AppState) -> i64 {
    s.db.with_conn(|c| Ok(c.query_row("SELECT count(*) FROM outbox", [], |r| r.get(0))?))
        .unwrap()
}

#[tokio::test]
async fn forward_re_attaches_the_originals_files_and_keeps_the_thread() {
    let c = ctx(true);
    set_after_pref(&c.state, "done");
    let mut m = mail("forward");
    m["after"] = json!("done");
    let (st, v) = call(&c.app, "POST", "/api/v1/send", Some(m)).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let id = v["outbox_id"].as_str().unwrap().to_string();
    let files = c
        .state
        .db
        .with_conn(move |x| outbox_attachments::load(x, &id))
        .unwrap();
    let names: Vec<_> = files.iter().map(|f| f.filename.as_str()).collect();
    assert_eq!(names, ["pic.png", "doc.pdf"]);
    // A forward is not an answer: the thread stays (as in the web composer).
    assert!(v.get("moved_to").is_none(), "{v}");
    assert_eq!(container(&c.state), "needs-answer");
    let payload: String = c
        .state
        .db
        .with_conn(|x| Ok(x.query_row("SELECT payload_json FROM outbox", [], |r| r.get(0))?))
        .unwrap();
    let e: OutgoingEmail = serde_json::from_str(&payload).unwrap();
    assert!(e.text.contains("Forwarded message"), "{}", e.text);
}

#[tokio::test]
async fn forward_needs_a_thread_and_a_fetch_failure_queues_nothing() {
    let c = ctx(false);
    let mut m = mail("forward");
    m.as_object_mut().unwrap().remove("thread");
    let (st, _) = call(&c.app, "POST", "/api/v1/send", Some(m)).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, v) = call(&c.app, "POST", "/api/v1/send", Some(mail("forward"))).await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE, "{v}");
    assert_eq!(outbox_count(&c.state), 0);
}

#[tokio::test]
async fn send_at_lands_as_a_scheduled_row_and_is_echoed() {
    let c = ctx(true);
    let at = now_unix() + 3600;
    let mut m = mail("new");
    m["send_at"] = json!(at);
    let (st, v) = call(&c.app, "POST", "/api/v1/send", Some(m)).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["send_at"], at);
    assert_eq!(
        v["undo_until"], at,
        "a scheduled send can be cancelled until it goes"
    );
    let rows = c
        .state
        .db
        .with_conn(|x| outbox::list_scheduled(x, now_unix()))
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, v["outbox_id"].as_str().unwrap());
    assert_eq!(rows[0].send_at, at);
    // Without send_at: v1 answer, no `send_at` field.
    let (st, v) = call(&c.app, "POST", "/api/v1/send", Some(mail("new"))).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert!(v.get("send_at").is_none(), "{v}");
    // Too far ahead: 400, nothing more stored.
    let mut m = mail("new");
    m["send_at"] = json!(now_unix() + 400 * 86_400);
    let (st, _) = call(&c.app, "POST", "/api/v1/send", Some(m)).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(outbox_count(&c.state), 2);
}

#[tokio::test]
async fn after_overrides_the_pref_and_cancel_undoes_the_move() {
    let c = ctx(true);
    set_after_pref(&c.state, "stay");
    let mut m = mail("reply");
    m["after"] = json!("done");
    let (st, v) = call(&c.app, "POST", "/api/v1/send", Some(m)).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["moved_to"], "done");
    assert_eq!(container(&c.state), "done");
    let uri = format!("/api/v1/outbox/{}", v["outbox_id"].as_str().unwrap());
    let (st, _) = call(&c.app, "DELETE", &uri, None).await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    assert_eq!(container(&c.state), "needs-answer");
    // `stay` wins over a `done` pref.
    set_after_pref(&c.state, "done");
    let mut m = mail("reply");
    m["after"] = json!("stay");
    let (st, v) = call(&c.app, "POST", "/api/v1/send", Some(m)).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert!(v.get("moved_to").is_none(), "{v}");
    assert_eq!(container(&c.state), "needs-answer");
    let mut m = mail("reply");
    m["after"] = json!("sideways");
    let (st, v) = call(&c.app, "POST", "/api/v1/send", Some(m)).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(v["error"]["code"], "bad_after");
}

#[tokio::test]
async fn project_stores_a_pending_row_and_unknown_is_400() {
    let c = ctx(true);
    c.state
        .db
        .with_conn(|x| {
            projects::create(x, "Acme", now_unix()).unwrap();
            Ok(())
        })
        .unwrap();
    let mut m = mail("new");
    m["project"] = json!("Acme");
    let (st, v) = call(&c.app, "POST", "/api/v1/send", Some(m)).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let id = v["outbox_id"].as_str().unwrap().to_string();
    let pending = c
        .state
        .db
        .with_conn(move |x| projects::pending_for_outbox(x, &id))
        .unwrap();
    assert_eq!(
        pending.as_deref(),
        Some(projects::label_of("Acme").as_str())
    );
    let mut m = mail("new");
    m["project"] = json!("Nope");
    let (st, _) = call(&c.app, "POST", "/api/v1/send", Some(m)).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(outbox_count(&c.state), 1);
}

#[tokio::test]
async fn resend_of_takes_the_failed_row_and_undo_restores_it() {
    let c = ctx(true);
    let failed = c
        .state
        .db
        .with_conn(|x| {
            let e = OutgoingEmail {
                from: "me@a.com".into(),
                to: vec!["b@y.com".into()],
                subject: "Plan".into(),
                text: "x".into(),
                ..Default::default()
            };
            let id = outbox::enqueue(x, "me@a.com", &serde_json::to_string(&e)?, 0)?;
            outbox::mark_failed(x, &id, "422")?;
            Ok(id)
        })
        .unwrap();
    let mut m = mail("new");
    m["resend_of"] = json!(failed);
    let (st, v) = call(&c.app, "POST", "/api/v1/send", Some(m.clone())).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let list = || c.state.db.with_conn(|x| outbox::list_failed(x)).unwrap();
    assert!(list().is_empty(), "the failed row is taken");
    let uri = format!("/api/v1/outbox/{}", v["outbox_id"].as_str().unwrap());
    let (st, _) = call(&c.app, "DELETE", &uri, None).await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    let back = list();
    assert_eq!(back.len(), 1);
    assert_eq!(back[0].id, failed);
    // Taken again, then a second resend of the same row is refused.
    let (st, _) = call(&c.app, "POST", "/api/v1/send", Some(m.clone())).await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = call(&c.app, "POST", "/api/v1/send", Some(m)).await;
    assert_eq!(st, StatusCode::CONFLICT);
}

fn scope(s: &AppState) -> Option<String> {
    s.db.with_conn(|c| email_server::db::push::kv_get(c, "notify_scope"))
        .unwrap()
}

#[tokio::test]
async fn device_scope_writes_notify_scope_and_refuses_other_values() {
    let c = ctx(true);
    let (st, _) = call(
        &c.app,
        "PUT",
        "/api/v1/device",
        Some(json!({"scope":"all"})),
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    assert_eq!(scope(&c.state).as_deref(), Some("all"));
    let (st, _) = call(
        &c.app,
        "PUT",
        "/api/v1/device",
        Some(json!({"scope":"loud"})),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(scope(&c.state).as_deref(), Some("all"));
    let (st, _) = call(
        &c.app,
        "PUT",
        "/api/v1/device",
        Some(json!({"scope":"important","hide_content":true})),
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    assert_eq!(scope(&c.state).as_deref(), Some("important"));
    // Without `scope` nothing changes.
    let (st, _) = call(
        &c.app,
        "PUT",
        "/api/v1/device",
        Some(json!({"hide_content":false})),
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    assert_eq!(scope(&c.state).as_deref(), Some("important"));
}

#[tokio::test]
async fn gmail_search_answers_stored_hits_and_counts_the_rest() {
    let c = ctx(true);
    let (st, v) = call(&c.app, "GET", "/api/v1/search?q=hello&gmail=1", None).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let ids: Vec<_> = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(ids, ["1"]);
    assert!(v["next"].is_null());
    assert!(
        v["notice"].as_str().unwrap().contains("1 result"),
        "{}",
        v["notice"]
    );
    let (st, v) = call(&c.app, "GET", "/api/v1/search?q=&gmail=1", None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(v["items"], json!([]));
}

#[tokio::test]
async fn gmail_search_failure_is_503() {
    let c = ctx(false);
    let (st, v) = call(&c.app, "GET", "/api/v1/search?q=hello&gmail=1", None).await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE, "{v}");
    assert_eq!(v["error"]["code"], "gmail_unavailable");
}

fn hue(s: &str) -> u32 {
    s.bytes()
        .fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b)))
        % 360
}

#[tokio::test]
async fn config_lists_user_labels_categories_and_presets() {
    let c = ctx(true);
    c.state
        .db
        .with_conn(|x| {
            let labels: Vec<String> = [
                "Work",
                "To do",
                "Snoozed",
                "Muted",
                "c/feed",
                "Delete/2027-01-01",
                "Delete/junk",
                "To be deleted",
                "Size/10MB+",
                "Projects/Acme",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect();
            let m = NewMessage {
                gm_msgid: 2,
                gm_thrid: 2,
                imap_uid: 2,
                message_id_header: "<m2@x>".into(),
                from_addr: "a@x.com".into(),
                subject: "w".into(),
                body_text: "w".into(),
                labels: labels.clone(),
                received_at: 1_700_000_100,
                ..Default::default()
            };
            upsert_message(x, &m, Container::Feed)?;
            email_server::db::workflow::refresh_thread_labels(x, 2)?;
            email_server::db::workflow::replace_gmail_labels(x, &["Receipts".to_string()])?;
            Ok(())
        })
        .unwrap();
    let (st, v) = call(&c.app, "GET", "/api/v1/config", None).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let names: Vec<_> = v["labels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Receipts", "Work"], "{v}");
    let work = &v["labels"][1];
    assert_eq!(work["hue"], hue("Work"));
    assert_eq!(work["n"], 1);
    assert_eq!(work["unread"], 1);
    assert_eq!(v["labels"][0]["n"], 0);
    assert_eq!(v["calendar"], false);
    assert_eq!(v["notify_scope"], "important");
    assert_eq!(v["kaihuman_url"], "https://app.kaihuman.com");
    assert_eq!(v["delete_after_days"], json!([14, 30, 182, 365]));
    // The `[dev]` label name, so the app hides it from label pickers like the server does.
    assert_eq!(v["dev_label"], "Dev");
    let cats = v["categories"].as_array().unwrap();
    assert_eq!(cats.len(), 10);
    assert_eq!(cats[0]["id"], "finance");
    assert_eq!(cats[0]["label"], "Finance");
}

#[tokio::test]
async fn config_needs_a_device_token() {
    let c = ctx(true);
    common::api_guard(&c.app, &c.state, &[("GET", "/api/v1/config")]).await;
}
