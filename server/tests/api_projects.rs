//! Mobile API v2 projects: list, create, rename, contacts, conflicts, guard, shapes.

mod common;
use common::router;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db, now_unix, projects};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use email_server::web::api::manage::model::{ContactsOut, ProjectOut, ProjectsOut};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

const CFG: &str = "[server]\nauth_token_env = \"PATH\"\n[gmail]\nusername = \"me@gmail.com\"\n";

struct Ctx {
    app: Router,
    state: AppState,
    _rx: mpsc::Receiver<email_server::imap::ImapCommand>,
}

fn ctx() -> Ctx {
    let cfg = Arc::new(Config::from_toml_str(CFG).unwrap());
    let (ui_tx, _) = broadcast::channel(64);
    let (imap_tx, rx) = mpsc::channel(1024);
    let state = AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    };
    common::test_device(&state);
    Ctx {
        app: router(state.clone()),
        state,
        _rx: rx,
    }
}

async fn call(app: &Router, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
    let r = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::AUTHORIZATION, common::bearer())
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.clone().oneshot(r).await.unwrap();
    let st = res.status();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (st, serde_json::from_slice(&b).unwrap_or(Value::Null))
}

#[tokio::test]
async fn create_list_rename_and_conflicts() {
    let c = ctx();
    let (st, v) = call(&c.app, "POST", "/api/v1/projects", json!({"name": "Acme"})).await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    assert_eq!(v["project"]["name"], "Acme");
    assert_eq!(v["project"]["threads"], 0);
    assert_eq!(v["project"]["editable"], true);
    assert!(v["project"].get("label").is_none());
    let o: ProjectOut = serde_json::from_value(v).unwrap();
    assert_eq!(o.project.name, "Acme");

    let (st, v) = call(&c.app, "POST", "/api/v1/projects", json!({"name": "acme"})).await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(v["error"]["code"], "conflict");
    let (st, _) = call(&c.app, "POST", "/api/v1/projects", json!({"name": "  "})).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    call(&c.app, "POST", "/api/v1/projects", json!({"name": "Beta"})).await;
    let (st, v) = call(&c.app, "GET", "/api/v1/projects", Value::Null).await;
    assert_eq!(st, StatusCode::OK);
    let l: ProjectsOut = serde_json::from_value(v).unwrap();
    let names: Vec<_> = l.items.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Acme", "Beta"]);

    let (st, v) = call(
        &c.app,
        "POST",
        "/api/v1/projects/rename",
        json!({"from": "Acme", "to": "Acme Corp"}),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["project"]["name"], "Acme Corp");
    let (st, v) = call(
        &c.app,
        "POST",
        "/api/v1/projects/rename",
        json!({"from": "Acme Corp", "to": "beta"}),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT, "{v}");
    assert_eq!(v["error"]["code"], "conflict");
    let (st, _) = call(
        &c.app,
        "POST",
        "/api/v1/projects/rename",
        json!({"from": "Nope", "to": "X"}),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn contacts_of_a_project() {
    let c = ctx();
    call(&c.app, "POST", "/api/v1/projects", json!({"name": "Acme"})).await;
    c.state
        .db
        .with_conn(|conn| {
            let m = NewMessage {
                gm_msgid: 1,
                gm_thrid: 1,
                imap_uid: 1,
                message_id_header: "<m1@x>".into(),
                from_addr: "pat@acme.example".into(),
                from_name: "Pat".into(),
                to_addrs: vec!["me@gmail.com".into()],
                subject: "hi".into(),
                body_text: "hello".into(),
                labels: vec!["\\Inbox".into()],
                received_at: 1_700_000_000,
                ..Default::default()
            };
            upsert_message(conn, &m, Container::NeedsAnswer)?;
            assert!(projects::set_thread(conn, 1, "Acme", true, now_unix())?);
            Ok(())
        })
        .unwrap();
    let (st, v) = call(
        &c.app,
        "GET",
        "/api/v1/projects/contacts?p=Acme",
        Value::Null,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let o: ContactsOut = serde_json::from_value(v).unwrap();
    let pat = o
        .items
        .iter()
        .find(|i| i.addr == "pat@acme.example")
        .unwrap();
    assert_eq!((pat.recv, pat.name.as_str(), pat.mine), (1, "Pat", false));
    let (st, v) = call(
        &c.app,
        "GET",
        "/api/v1/projects/contacts?p=Zed",
        Value::Null,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(v["error"]["code"], "not_found");
}

#[tokio::test]
async fn guard_and_shapes() {
    let c = ctx();
    common::api_guard(
        &c.app,
        &c.state,
        &[
            ("GET", "/api/v1/projects"),
            ("POST", "/api/v1/projects"),
            ("POST", "/api/v1/projects/rename"),
            ("GET", "/api/v1/projects/contacts?p=A"),
        ],
    )
    .await;
    let p = json!({"name":"A","threads":2,"unread_threads":1,"last_at":5,"contacts":3,"hue":200,"editable":true});
    let o: ProjectOut = serde_json::from_value(json!({ "project": p })).unwrap();
    assert_eq!(serde_json::to_value(&o).unwrap()["project"], p);
    let no_last =
        json!({"name":"A","threads":0,"unread_threads":0,"contacts":0,"hue":1,"editable":false});
    let o: ProjectOut = serde_json::from_value(json!({ "project": no_last })).unwrap();
    assert_eq!(serde_json::to_value(&o).unwrap()["project"], no_last);
}
