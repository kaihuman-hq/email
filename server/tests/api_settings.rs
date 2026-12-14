//! Mobile API (WP-S4): `PUT /api/v1/prefs`, `/api/v1/signatures`, `/api/v1/sync/problems/*`.

mod common;
use common::router;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::imap_queue::{self, MAX_TRIES, Op};
use email_server::db::{Db, now_unix};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use email_server::web::api::manage::model::{Sig, SigIn, SigsOut, SyncProblems};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

const CFG: &str = r#"
[server]
auth_token_env = "PATH"
[gmail]
username = "me@gmail.com"
[providers.rs]
type = "resend"
api_key_env = "Y"
[[identities]]
email = "me@a.com"
name = "Me"
provider = "rs"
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
    Ctx {
        app: router(state.clone()),
        state,
        _rx: rx,
    }
}

async fn call(c: &Ctx, method: &str, path: &str, body: Value) -> (StatusCode, Value) {
    let r = Request::builder()
        .method(method)
        .uri(path)
        .header(header::AUTHORIZATION, common::bearer())
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = c.app.clone().oneshot(r).await.unwrap();
    let st = res.status();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (st, serde_json::from_slice(&b).unwrap_or(Value::Null))
}

#[tokio::test]
async fn prefs_allow_list_and_full_answer() {
    let c = ctx();
    let (st, v) = call(
        &c,
        "PUT",
        "/api/v1/prefs",
        json!({"after_send":"stay","start":"today","theme":"dark","undo_seconds":10}),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["after_send"], "stay");
    assert_eq!(v["start"], "today");
    assert_eq!(v["theme"], "dark");
    assert_eq!(v["keys"], "on", "the full prefs come back: {v}");
    assert!(v["keymap"].is_object());
    // Persisted: the web read sees it too.
    let p = c
        .state
        .db
        .with_conn(|x| email_server::db::prefs::load(x))
        .unwrap();
    assert_eq!(p.after_send, "stay");

    // Not on the list, or a bad value: 400 bad_pref, nothing written.
    for body in [
        json!({"keymap": {}}),
        json!({"zoom": "1.15"}),
        json!({"theme": "dark", "keys": "off"}),
        json!({"theme": "neon"}),
        json!({"undo_seconds": "ten"}),
    ] {
        let (st, v) = call(&c, "PUT", "/api/v1/prefs", body.clone()).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{body}: {v}");
        assert_eq!(v["error"]["code"], "bad_pref", "{body}");
    }
    let p = c
        .state
        .db
        .with_conn(|x| email_server::db::prefs::load(x))
        .unwrap();
    assert_eq!((p.theme.as_str(), p.keys.as_str()), ("dark", "on"));
}

#[tokio::test]
async fn signatures_get_and_put() {
    let c = ctx();
    let (st, v) = call(&c, "GET", "/api/v1/signatures", Value::Null).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let list: SigsOut = serde_json::from_value(v).unwrap();
    assert!(list.items.iter().any(|s| s.addr == "me@a.com"), "{list:?}");

    let (st, v) = call(
        &c,
        "PUT",
        "/api/v1/signatures/me@a.com",
        json!({"markdown":"Best,\n**Me**\n","new_mail":true,"replies":false}),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let s: Sig = serde_json::from_value(v).unwrap();
    assert_eq!(s.addr, "me@a.com");
    assert_eq!(s.markdown, "Best,\n**Me**");
    assert!(s.new_mail && !s.replies);
    let list: SigsOut =
        serde_json::from_value(call(&c, "GET", "/api/v1/signatures", Value::Null).await.1).unwrap();
    assert_eq!(list.items.iter().find(|x| x.addr == "me@a.com"), Some(&s));

    let (st, _) = call(
        &c,
        "PUT",
        "/api/v1/signatures/nobody@x.example",
        json!({"markdown":"x","new_mail":true,"replies":true}),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, _) = call(
        &c,
        "PUT",
        "/api/v1/signatures/me@a.com",
        json!({"markdown":"x".repeat(3000),"new_mail":true,"replies":true}),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

fn park(c: &Ctx) -> i64 {
    c.state
        .db
        .with_conn(|x| {
            let id = imap_queue::push(
                x,
                None,
                &Op::Flags {
                    uids: vec![1],
                    add: vec!["\\Seen".into()],
                    remove: vec![],
                },
                now_unix(),
            )?;
            x.execute(
                "UPDATE imap_queue SET tries = ?2, last_error = 'NO' WHERE id = ?1",
                rusqlite::params![id, MAX_TRIES],
            )?;
            Ok(id)
        })
        .unwrap()
}

fn parked(c: &Ctx) -> usize {
    c.state
        .db
        .with_conn(|x| Ok(imap_queue::parked(x)?.len()))
        .unwrap()
}

#[tokio::test]
async fn sync_problem_retry_and_drop() {
    let c = ctx();
    let (a, b) = (park(&c), park(&c));
    assert_eq!(parked(&c), 2);
    let (st, v) = call(&c, "GET", "/api/v1/sync/problems", Value::Null).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let items = v["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{v}");
    assert_eq!(items[0]["id"], a.to_string());
    assert_eq!(items[0]["kind"], "flags");
    assert_eq!(items[0]["add"], json!(["\\Seen"]));
    assert_eq!(items[0]["tries"], MAX_TRIES);
    assert_eq!(items[0]["error"], "NO");
    assert!(items[0]["at"].is_i64());
    assert!(items[0].get("thread").is_none() && items[0].get("subject").is_none());
    let (st, _) = call(
        &c,
        "POST",
        &format!("/api/v1/sync/problems/{a}/retry"),
        Value::Null,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    assert_eq!(parked(&c), 1, "retry makes the row due again");
    let (st, _) = call(
        &c,
        "DELETE",
        &format!("/api/v1/sync/problems/{b}"),
        Value::Null,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    assert_eq!(parked(&c), 0);
    let left: i64 = c
        .state
        .db
        .with_conn(|x| Ok(x.query_row("SELECT count(*) FROM imap_queue", [], |r| r.get(0))?))
        .unwrap();
    assert_eq!(left, 1, "only the dropped row is gone");
    let (st, v) = call(
        &c,
        "DELETE",
        &format!("/api/v1/sync/problems/{b}"),
        Value::Null,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND, "{v}");
    let (st, _) = call(&c, "POST", "/api/v1/sync/problems/x/retry", Value::Null).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn paths_need_a_bearer_token() {
    let c = ctx();
    common::api_guard(
        &c.app,
        &c.state,
        &[
            ("PUT", "/api/v1/prefs"),
            ("GET", "/api/v1/sync/problems"),
            ("GET", "/api/v1/signatures"),
            ("PUT", "/api/v1/signatures/me@a.com"),
            ("POST", "/api/v1/sync/problems/1/retry"),
            ("DELETE", "/api/v1/sync/problems/1"),
        ],
    )
    .await;
}

#[test]
fn model_round_trips() {
    let v = json!({"items":[{"addr":"a@b","markdown":"x","new_mail":true,"replies":false}]});
    let o: SigsOut = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(serde_json::to_value(&o).unwrap(), v);
    let i = json!({"markdown":"m","new_mail":false,"replies":true});
    let o: SigIn = serde_json::from_value(i.clone()).unwrap();
    assert_eq!(serde_json::to_value(&o).unwrap(), i);
    let p = json!({"items":[{"id":"3","thread":"12","subject":"Hi","kind":"labels","add":["A"],"remove":[],"tries":5,"error":"NO","at":9},
        {"id":"4","kind":"flags","add":[],"remove":["\\Seen"],"tries":5,"at":10}]});
    let o: SyncProblems = serde_json::from_value(p.clone()).unwrap();
    assert_eq!(serde_json::to_value(&o).unwrap(), p);
}
