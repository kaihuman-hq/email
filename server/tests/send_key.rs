//! Offline outbox (native-feel): a send replayed after a lost answer carries the same
//! `client_key` and must never queue the mail twice.

mod common;
use common::{cookie, router};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db};
use email_server::sender::{OutgoingEmail, SenderRegistry};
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

async fn req(app: &Router, method: &str, uri: &str, body: &str) -> (StatusCode, String) {
    let r = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::COOKIE, cookie())
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.clone().oneshot(r).await.unwrap();
    let st = res.status();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (st, String::from_utf8_lossy(&b).into_owned())
}

/// (id, payload, send_at, batch_id) of every outbox row, by insert order.
fn rows(s: &AppState) -> Vec<(String, OutgoingEmail, i64, Option<String>)> {
    s.db.with_conn(|c| {
        let mut st =
            c.prepare("SELECT id, payload_json, send_at, batch_id FROM outbox ORDER BY rowid")?;
        let v = st
            .query_map([], |r| {
                let p: String = r.get(1)?;
                Ok((
                    r.get(0)?,
                    serde_json::from_str(&p).unwrap(),
                    r.get(2)?,
                    r.get(3)?,
                ))
            })?
            .collect::<Result<_, _>>()?;
        Ok(v)
    })
    .unwrap()
}

fn outbox_id_in(html: &str) -> String {
    let k = "data-outbox-id=\"";
    let i = html.find(k).expect("toast with outbox id") + k.len();
    html[i..].split('"').next().unwrap().to_string()
}

const MAIL: &str = "to=a%40x.com&subject=Hello&body=Hi+there";

#[tokio::test]
async fn same_client_key_queues_the_mail_once() {
    let c = ctx();
    let body = format!("{MAIL}&client_key=k-123e4567");
    let (st, a) = req(&c.app, "POST", "/send", &body).await;
    assert_eq!(st, StatusCode::OK, "{a}");
    let (st, b) = req(&c.app, "POST", "/send", &body).await;
    assert_eq!(st, StatusCode::OK, "{b}");
    assert_eq!(
        rows(&c.state).len(),
        1,
        "replay must not queue a second mail"
    );
    assert_eq!(
        outbox_id_in(&a),
        outbox_id_in(&b),
        "the replay answers with the first send"
    );
}

#[tokio::test]
async fn other_keys_and_no_key_send_each_time() {
    let c = ctx();
    for k in ["&client_key=k-a", "&client_key=k-b", "", ""] {
        let (st, h) = req(&c.app, "POST", "/send", &format!("{MAIL}{k}")).await;
        assert_eq!(st, StatusCode::OK, "{h}");
    }
    assert_eq!(rows(&c.state).len(), 4);
}

#[tokio::test]
async fn a_refused_send_frees_its_key() {
    let c = ctx();
    let (st, _) = req(&c.app, "POST", "/send", "to=not-an-address&client_key=k-x").await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, h) = req(&c.app, "POST", "/send", &format!("{MAIL}&client_key=k-x")).await;
    assert_eq!(st, StatusCode::OK, "{h}");
    assert_eq!(rows(&c.state).len(), 1);
}

#[tokio::test]
async fn a_malformed_key_is_refused() {
    let c = ctx();
    let long = "k".repeat(80);
    for k in ["a b", "<x>", long.as_str()] {
        let (st, _) = req(&c.app, "POST", "/send", &format!("{MAIL}&client_key={k}")).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{k}");
    }
    assert_eq!(rows(&c.state).len(), 0);
}
