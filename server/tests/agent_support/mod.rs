//! Helpers of the agent API tests: an `AppState`, the MCP router behind a layer that plays the
//! bearer layer (inserts a `Grant`), JSON-RPC calls, counters.
#![allow(dead_code)]

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::Router;
use axum::body::Body;
use axum::extract::Request;
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::Response;
use email_server::agent::contract::{Grant, Scope};
use email_server::agent::mcp;
use email_server::config::Config;
use email_server::db::Container;
use email_server::db::Db;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

pub const CFG: &str = r#"
[server]
auth_token_env = "PATH"
[gmail]
username = "me@gmail.com"
default_identity = false
[providers.cf]
type = "cloudflare"
account_id = "a"
api_token_env = "X"
[[identities]]
email = "me@a.com"
name = "Me"
provider = "cf"
default = true
[[identities]]
email = "other@b.com"
provider = "cf"
"#;

pub fn state() -> AppState {
    let cfg = Arc::new(Config::from_toml_str(CFG).unwrap());
    let (ui_tx, _) = broadcast::channel(64);
    let (imap_tx, rx) = mpsc::channel(64);
    std::mem::forget(rx);
    AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    }
}

/// A unique 16-hex grant id (buckets and strikes are process-wide).
pub fn grant_id() -> String {
    static N: AtomicU64 = AtomicU64::new(0x1000);
    format!("{:016x}", N.fetch_add(1, Ordering::Relaxed))
}

pub const ALL: [Scope; 7] = [
    Scope::MailSearch,
    Scope::MailRead,
    Scope::ContactsRead,
    Scope::CalendarRead,
    Scope::DraftsWrite,
    Scope::SendRequest,
    Scope::OrganizeWrite,
];

pub fn grant(scopes: &[Scope]) -> Grant {
    Grant {
        id: grant_id(),
        client_name: "test".into(),
        scopes: scopes.to_vec(),
        expires_at: i64::MAX,
        personal: false,
        ip: None,
    }
}

/// The MCP router for `grant` (`None` = no bearer layer ran).
pub fn app(state: &AppState, grant: Option<Grant>) -> Router {
    let r = mcp::router().with_state(state.clone());
    match grant {
        Some(g) => r.layer(middleware::from_fn(move |mut req: Request, next: Next| {
            let g = g.clone();
            async move {
                req.extensions_mut().insert(g);
                next.run(req).await
            }
        })),
        None => r,
    }
}

pub async fn send(app: &Router, req: Request<Body>) -> (StatusCode, String) {
    let res: Response = app.clone().oneshot(req).await.unwrap();
    let st = res.status();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (st, String::from_utf8_lossy(&b).into_owned())
}

pub fn post(body: impl Into<Body>) -> Request<Body> {
    Request::post("/mcp")
        .header("content-type", "application/json")
        .body(body.into())
        .unwrap()
}

pub async fn rpc(app: &Router, body: Value) -> (StatusCode, Value) {
    let (st, t) = send(app, post(body.to_string())).await;
    (st, serde_json::from_str(&t).unwrap_or(Value::Null))
}

/// `tools/call`: (HTTP status, JSON-RPC response).
pub async fn call(app: &Router, name: &str, args: Value) -> (StatusCode, Value) {
    rpc(
        app,
        json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
               "params": {"name": name, "arguments": args}}),
    )
    .await
}

/// The structured result of a tool call and its `isError` flag.
pub fn result(v: &Value) -> (&Value, bool) {
    (
        &v["result"]["structuredContent"],
        v["result"]["isError"].as_bool().unwrap_or(false),
    )
}

pub fn count(s: &AppState, sql: &'static str) -> i64 {
    s.db.with_conn(|c| Ok(c.query_row(sql, [], |r| r.get(0))?))
        .unwrap()
}

pub fn outbox_count(s: &AppState) -> i64 {
    count(s, "SELECT COUNT(*) FROM outbox")
}

pub fn audit_count(s: &AppState) -> i64 {
    count(s, "SELECT COUNT(*) FROM agent_audit")
}

pub fn draft_rows(s: &AppState) -> i64 {
    count(s, "SELECT COUNT(*) FROM drafts")
}

pub fn thread(s: &AppState, id: i64, to: &[&str]) {
    s.db.with_conn(|c| {
        let m = NewMessage {
            gm_msgid: id,
            gm_thrid: id,
            imap_uid: id as u32,
            message_id_header: format!("<m{id}@x>"),
            from_addr: "a@x.com".into(),
            to_addrs: to.iter().map(|t| t.to_string()).collect(),
            subject: "hi".into(),
            body_text: "hello".into(),
            labels: vec!["\\Inbox".into()],
            received_at: 1_700_000_000,
            ..Default::default()
        };
        upsert_message(c, &m, Container::NeedsAnswer)?;
        Ok(())
    })
    .unwrap();
}

/// Save a draft as `app`'s grant; the draft id.
pub async fn save(app: &Router, idem: &str, to: &str, body: &str) -> String {
    let (st, v) = call(
        app,
        "save_draft",
        json!({"to": [to], "subject": "S", "body": body, "idem": idem}),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let (r, err) = result(&v);
    assert!(!err, "{v}");
    r["draft"].as_str().unwrap().to_string()
}

/// A message to seed (`seed` stores it as one thread `id`).
pub struct Mail {
    pub id: i64,
    pub from: &'static str,
    pub name: &'static str,
    pub subject: String,
    pub body: String,
    pub html: Option<String>,
    pub container: Container,
    pub labels: Vec<&'static str>,
    pub read: bool,
    pub at: i64,
    pub headers: Vec<(&'static str, &'static str)>,
}

impl Mail {
    pub fn new(id: i64) -> Mail {
        Mail {
            id,
            from: "pat@friend.example",
            name: "Pat",
            subject: format!("Subject {id}"),
            body: format!("Body of {id} with the word zebra"),
            html: None,
            container: Container::NeedsAnswer,
            labels: vec!["\\Inbox"],
            read: false,
            at: 1_700_000_000 + id,
            headers: vec![],
        }
    }
}

/// Store `m` as message `m.id * 100 + n` of thread `m.id` (`n` = extra messages of one thread
/// use `seed_more`).
pub fn seed(s: &AppState, m: Mail) {
    seed_msg(s, &m, m.id);
}

pub fn seed_msg(s: &AppState, m: &Mail, gm_msgid: i64) {
    s.db.with_conn(|c| {
        let mut headers = email_server::workflow::Headers::default();
        for (k, v) in &m.headers {
            headers.insert(k.to_string(), v.to_string());
        }
        let nm = NewMessage {
            gm_msgid,
            gm_thrid: m.id,
            imap_uid: gm_msgid as u32,
            message_id_header: format!("<m{gm_msgid}@x>"),
            from_addr: m.from.into(),
            from_name: m.name.into(),
            to_addrs: vec!["me@a.com".into()],
            subject: m.subject.clone(),
            body_text: m.body.clone(),
            body_html_clean: m.html.clone(),
            labels: m.labels.iter().map(|l| l.to_string()).collect(),
            is_read: m.read,
            received_at: m.at,
            headers,
            ..Default::default()
        };
        upsert_message(c, &nm, m.container)?;
        Ok(())
    })
    .unwrap();
}

pub fn queue_rows(s: &AppState) -> i64 {
    count(s, "SELECT COUNT(*) FROM imap_queue")
}

pub fn container_of(s: &AppState, id: i64) -> String {
    s.db.with_conn(|c| {
        Ok(c.query_row(
            "SELECT container FROM threads WHERE gm_thrid = ?1",
            [id],
            |r| r.get(0),
        )?)
    })
    .unwrap()
}

pub fn unread_of(s: &AppState, id: i64) -> i64 {
    s.db.with_conn(|c| {
        Ok(c.query_row(
            "SELECT unread_count FROM threads WHERE gm_thrid = ?1",
            [id],
            |r| r.get(0),
        )?)
    })
    .unwrap()
}

/// Ok result of a tool call (panics on error / HTTP failure).
pub async fn ok(app: &Router, name: &str, args: Value) -> Value {
    let (st, v) = call(app, name, args).await;
    assert_eq!(st, StatusCode::OK, "{name}: {v}");
    let (r, err) = result(&v);
    assert!(!err, "{name}: {v}");
    r.clone()
}

/// The `error` code of a refused / failed tool call.
pub async fn fails(app: &Router, name: &str, args: Value) -> (StatusCode, String) {
    let (st, v) = call(app, name, args).await;
    let (r, err) = result(&v);
    assert!(err, "{name} should fail: {v}");
    (st, r["error"].as_str().unwrap_or("").to_string())
}
