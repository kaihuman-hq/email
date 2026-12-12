//! Mobile API `POST /api/v1/send` and `DELETE /api/v1/outbox/{id}`.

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
        _rx: rx,
    }
}

async fn call(app: &Router, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let r = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::COOKIE, cookie())
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.map(|b| b.to_string()).unwrap_or_default()))
        .unwrap();
    let res = app.clone().oneshot(r).await.unwrap();
    let st = res.status();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (st, serde_json::from_slice(&b).unwrap_or(Value::Null))
}

fn reply(mode: &str) -> Value {
    json!({"from":"me@a.com","to":["a@x.com"],"subject":"Re: hi","body":"ok","thread":"1",
           "mode":mode,"quote":"below","tzo":-60})
}

fn outbox_rows(s: &AppState) -> Vec<(String, String)> {
    s.db.with_conn(|c| {
        let mut st = c.prepare("SELECT id, payload_json FROM outbox")?;
        Ok(st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<Vec<_>, _>>()?)
    })
    .unwrap()
}

fn set_after(s: &AppState, v: &str) {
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

#[tokio::test]
async fn send_queues_a_row_and_delete_cancels_then_409() {
    let c = ctx();
    set_after(&c.state, "stay");
    let (st, v) = call(&c.app, "POST", "/api/v1/send", Some(reply("reply"))).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let rows = outbox_rows(&c.state);
    assert_eq!(rows.len(), 1);
    assert_eq!(v["outbox_id"], rows[0].0);
    let now = email_server::db::now_unix();
    let until = v["undo_until"].as_i64().unwrap();
    assert!((now + 5..=now + 15).contains(&until), "{until}");
    assert!(v.get("moved_to").is_none());
    assert!(rows[0].1.contains("Re: hi") && rows[0].1.contains("a@x.com"));

    let uri = format!("/api/v1/outbox/{}", rows[0].0);
    let (st, _) = call(&c.app, "DELETE", &uri, None).await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    let (st, v) = call(&c.app, "DELETE", &uri, None).await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(v["error"]["code"], "too_late");
}

#[tokio::test]
async fn after_send_pref_moves_the_thread_and_cancel_restores_it() {
    let c = ctx();
    c.state
        .db
        .with_conn(|conn| {
            let m = json!({"after_send": "done"});
            email_server::db::prefs::update(conn, m.as_object().unwrap()).unwrap();
            Ok(())
        })
        .unwrap();
    let (st, v) = call(&c.app, "POST", "/api/v1/send", Some(reply("reply_all"))).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["moved_to"], "done");
    assert_eq!(container(&c.state), "done");
    let uri = format!("/api/v1/outbox/{}", v["outbox_id"].as_str().unwrap());
    let (st, _) = call(&c.app, "DELETE", &uri, None).await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    assert_eq!(container(&c.state), "needs-answer");
}

#[tokio::test]
async fn bad_input_is_a_400_and_stores_nothing() {
    let c = ctx();
    let mut bad = reply("reply");
    bad["to"] = json!(["nobody"]);
    let (st, v) = call(&c.app, "POST", "/api/v1/send", Some(bad)).await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{v}");
    assert!(v["error"]["code"].is_string());
    let (st, _) = call(&c.app, "POST", "/api/v1/send", Some(reply("sideways"))).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let mut no_thread = reply("reply");
    no_thread.as_object_mut().unwrap().remove("thread");
    let (st, _) = call(&c.app, "POST", "/api/v1/send", Some(no_thread)).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert!(outbox_rows(&c.state).is_empty());
}

#[tokio::test]
async fn new_mail_has_no_thread_and_no_move() {
    let c = ctx();
    let mut m = reply("new");
    m.as_object_mut().unwrap().remove("thread");
    let (st, v) = call(&c.app, "POST", "/api/v1/send", Some(m)).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert!(v.get("moved_to").is_none());
    assert_eq!(outbox_rows(&c.state).len(), 1);
}

#[tokio::test]
async fn draft_key_deletes_the_server_draft_on_success_only() {
    let c = ctx();
    let put = |key: &'static str| {
        let r = Request::builder()
            .method("PUT")
            .uri(format!("/drafts/{key}"))
            .header(header::COOKIE, cookie())
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({"body":"x","fields":{},"updated_at":1}).to_string(),
            ))
            .unwrap();
        c.app.clone().oneshot(r)
    };
    assert!(put("7").await.unwrap().status().is_success());
    let count = || {
        c.state
            .db
            .with_conn(|q| {
                Ok(
                    q.query_row("SELECT count(*) FROM drafts WHERE key = '7'", [], |r| {
                        r.get::<_, i64>(0)
                    })?,
                )
            })
            .unwrap()
    };
    assert_eq!(count(), 1);
    let mut bad = reply("reply");
    bad["to"] = json!(["nobody"]);
    bad["draft_key"] = json!("7");
    let (st, _) = call(&c.app, "POST", "/api/v1/send", Some(bad)).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(count(), 1, "a failed send keeps the draft");
    let mut ok = reply("reply");
    ok["draft_key"] = json!("7");
    let (st, v) = call(&c.app, "POST", "/api/v1/send", Some(ok)).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(count(), 0);
}

#[tokio::test]
async fn display_name_with_a_comma_is_one_recipient() {
    let c = ctx();
    let mut m = reply("new");
    m.as_object_mut().unwrap().remove("thread");
    m["to"] = json!(["Doe, John <a@b.example>", "c@d.example"]);
    let (st, v) = call(&c.app, "POST", "/api/v1/send", Some(m)).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let p: Value = serde_json::from_str(&outbox_rows(&c.state)[0].1).unwrap();
    assert_eq!(p["to"], json!(["a@b.example", "c@d.example"]));
}

#[tokio::test]
async fn api_home_is_not_served_without_a_session() {
    let c = ctx();
    for uri in ["/api/v1/home", "/api/v1/meta"] {
        let res = c
            .app
            .clone()
            .oneshot(Request::get(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert!(
            res.status() != StatusCode::OK,
            "{uri} served without auth: {}",
            res.status()
        );
    }
}
