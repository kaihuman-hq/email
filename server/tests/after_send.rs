//! v21 WP-A "after send": `POST /send` with `after=done|waiting` moves the thread in the same
//! transaction as the outbox insert; undo moves it back.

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

fn container(s: &AppState, t: i64) -> String {
    s.db.with_conn(|c| {
        Ok(email_server::db::threads::get_thread(c, t)?
            .unwrap()
            .container)
    })
    .unwrap()
}

fn count(s: &AppState, sql: &'static str) -> i64 {
    s.db.with_conn(|c| Ok(c.query_row(sql, [], |r| r.get(0))?))
        .unwrap()
}

fn queue_rows(s: &AppState) -> i64 {
    count(s, "SELECT count(*) FROM imap_queue")
}

fn outbox_id(s: &AppState) -> String {
    s.db.with_conn(|c| Ok(c.query_row("SELECT id FROM outbox", [], |r| r.get(0))?))
        .unwrap()
}

const BASE: &str = "to=a%40x.com&subject=Re&body=ok&thread=";

#[tokio::test]
async fn done_moves_thread_and_queues_label_then_undo_restores() {
    let c = ctx();
    let (st, h) = req(&c.app, "POST", "/send", &format!("{BASE}1&after=done")).await;
    assert_eq!(st, StatusCode::OK, "{h}");
    assert_eq!(container(&c.state, 1), "done");
    assert_eq!(queue_rows(&c.state), 1);
    let id = outbox_id(&c.state);
    let (st, _) = req(&c.app, "DELETE", &format!("/outbox/{id}"), "").await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(container(&c.state, 1), "needs-answer");
    assert_eq!(queue_rows(&c.state), 2);
    assert_eq!(
        count(
            &c.state,
            "SELECT count(*) FROM app_kv WHERE key LIKE 'after_send:%'"
        ),
        0
    );
}

#[tokio::test]
async fn waiting_moves_and_same_container_does_not() {
    let c = ctx();
    let (st, _) = req(&c.app, "POST", "/send", &format!("{BASE}1&after=waiting")).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(container(&c.state, 1), "waiting");
    assert_eq!(queue_rows(&c.state), 1);
    // Thread 2 already waits: nothing moves, nothing queued, no undo record.
    let (st, _) = req(&c.app, "POST", "/send", &format!("{BASE}2&after=waiting")).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(container(&c.state, 2), "waiting");
    assert_eq!(queue_rows(&c.state), 1);
    assert_eq!(
        count(
            &c.state,
            "SELECT count(*) FROM app_kv WHERE key LIKE 'after_send:%'"
        ),
        1
    );
}

#[tokio::test]
async fn stay_missing_new_mail_and_bad_value() {
    let c = ctx();
    for body in [
        format!("{BASE}1&after=stay"),
        format!("{BASE}1"),
        "to=a%40x.com&subject=New&body=hi&after=done".to_string(),
    ] {
        let (st, h) = req(&c.app, "POST", "/send", &body).await;
        assert_eq!(st, StatusCode::OK, "{h}");
    }
    assert_eq!(container(&c.state, 1), "needs-answer");
    assert_eq!(queue_rows(&c.state), 0);
    assert_eq!(count(&c.state, "SELECT count(*) FROM outbox"), 3);
    let (st, _) = req(&c.app, "POST", "/send", &format!("{BASE}1&after=archive")).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(count(&c.state, "SELECT count(*) FROM outbox"), 3);
    assert_eq!(container(&c.state, 1), "needs-answer");
}

const KEYS: &str = "SELECT count(*) FROM app_kv WHERE key LIKE 'after_send:%'";

#[tokio::test]
async fn a_todo_stays_a_todo() {
    let c = ctx();
    c.state
        .db
        .with_conn(|conn| {
            email_server::db::thread_state::set_todo(conn, 1, true, None)?;
            Ok(())
        })
        .unwrap();
    let q0 = queue_rows(&c.state);
    let (st, _) = req(&c.app, "POST", "/send", &format!("{BASE}1&after=waiting")).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(container(&c.state, 1), "done");
    assert_eq!(queue_rows(&c.state), q0);
    assert_eq!(count(&c.state, KEYS), 0);
}

#[tokio::test]
async fn undo_after_a_later_move_keeps_the_later_move() {
    let c = ctx();
    req(&c.app, "POST", "/send", &format!("{BASE}1&after=done")).await;
    let id = outbox_id(&c.state);
    c.state
        .db
        .with_conn(|conn| {
            email_server::db::threads::set_container(conn, 1, Container::Feed)?;
            Ok(())
        })
        .unwrap();
    let (st, _) = req(&c.app, "DELETE", &format!("/outbox/{id}"), "").await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(container(&c.state, 1), "feed");
}

#[tokio::test]
async fn keys_of_sends_no_longer_queued_are_pruned() {
    let c = ctx();
    req(&c.app, "POST", "/send", &format!("{BASE}1&after=done")).await;
    c.state
        .db
        .with_conn(|conn| {
            conn.execute("UPDATE outbox SET status = 'sent'", [])?;
            Ok(())
        })
        .unwrap();
    req(&c.app, "POST", "/send", &format!("{BASE}2&after=done")).await;
    assert_eq!(count(&c.state, KEYS), 1);
}
