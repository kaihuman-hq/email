//! A failed `imap_queue` insert answers 503 and leaves the local change undone; nothing goes
//! over the IMAP channel (v21 WP-E).

mod common;
use common::{cookie, router};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{self, NewMessage, upsert_message};
use email_server::db::{Container, Db};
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
provider = "cf"
"#;

struct Ctx {
    app: Router,
    state: AppState,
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

fn add(state: &AppState, msgid: i64, thrid: i64, from: &str, c: Container) {
    state
        .db
        .with_conn(|conn| {
            let m = NewMessage {
                gm_msgid: msgid,
                gm_thrid: thrid,
                imap_uid: msgid as u32,
                message_id_header: format!("<m{msgid}@x>"),
                from_addr: from.into(),
                subject: format!("s{msgid}"),
                body_text: "hi".into(),
                received_at: 1_700_000_000 + msgid,
                ..Default::default()
            };
            upsert_message(conn, &m, c)?;
            Ok(())
        })
        .unwrap();
}

async fn post(app: &Router, uri: &str, body: &str, json: bool) -> (StatusCode, String) {
    let mut req = Request::post(uri)
        .header(header::COOKIE, cookie())
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    if json {
        req = req.header(header::ACCEPT, "application/json");
    }
    let res = app
        .clone()
        .oneshot(req.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let st = res.status();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (st, String::from_utf8_lossy(&b).into_owned())
}

fn fail_inserts(state: &AppState) {
    state
        .db
        .with_conn(|c| {
            c.execute_batch(
                "CREATE TRIGGER t BEFORE INSERT ON imap_queue
                 BEGIN SELECT RAISE(ABORT,'closed'); END;",
            )?;
            Ok(())
        })
        .unwrap();
}

fn container_of(state: &AppState, id: i64) -> String {
    state
        .db
        .with_conn(|c| threads::get_thread(c, id))
        .unwrap()
        .unwrap()
        .container
}

#[tokio::test]
async fn container_move_rolls_back_when_the_queue_insert_fails() {
    let mut c = ctx();
    add(&c.state, 1, 10, "a@x.com", Container::NeedsAnswer);
    fail_inserts(&c.state);
    let (st, body) = post(&c.app, "/threads/10/container", "container=feed", false).await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert!(body.contains("Could not queue the Gmail change"), "{body}");
    assert_eq!(container_of(&c.state, 10), "needs-answer");
    assert!(
        c.imap_rx.try_recv().is_err(),
        "nothing sent over the channel"
    );
}

#[tokio::test]
async fn workflow_label_rolls_back_when_the_queue_insert_fails() {
    let mut c = ctx();
    add(&c.state, 1, 10, "a@x.com", Container::NeedsAnswer);
    fail_inserts(&c.state);
    let (st, body) = post(&c.app, "/threads/10/labels", "label=Foo", false).await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert!(
        c.imap_rx.try_recv().is_err(),
        "nothing sent over the channel"
    );
}

fn unread_count(state: &AppState, id: i64) -> i64 {
    state
        .db
        .with_conn(|c| {
            Ok(c.query_row(
                "SELECT COUNT(*) FROM messages WHERE gm_thrid = ?1 AND is_read = 0",
                [id],
                |r| r.get(0),
            )?)
        })
        .unwrap()
}

#[tokio::test]
async fn thread_open_still_renders_when_the_queue_insert_fails() {
    let c = ctx();
    add(&c.state, 1, 10, "a@x.com", Container::NeedsAnswer);
    fail_inserts(&c.state);
    let res = c
        .app
        .clone()
        .oneshot(
            Request::get("/threads/10")
                .header(header::COOKIE, cookie())
                .header("hx-request", "true")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
}

#[tokio::test]
async fn mark_read_rolls_back_when_the_queue_insert_fails() {
    let c = ctx();
    add(&c.state, 1, 10, "a@x.com", Container::NeedsAnswer);
    fail_inserts(&c.state);
    let (st, body) = post(&c.app, "/threads/10/read", "value=true", true).await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert!(body.contains("nothing was changed"), "{body}");
    assert_eq!(unread_count(&c.state, 10), 1);
}

#[tokio::test]
async fn set_aside_rolls_back_when_the_queue_insert_fails() {
    let c = ctx();
    add(&c.state, 1, 10, "a@x.com", Container::NeedsAnswer);
    fail_inserts(&c.state);
    let (st, body) = post(&c.app, "/threads/10/pin", "value=true", false).await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert!(body.contains("nothing was changed"), "{body}");
    let pinned = c
        .state
        .db
        .with_conn(|conn| email_server::db::thread_state::get(conn, 10))
        .unwrap()
        .unwrap()
        .pinned;
    assert!(!pinned);
}

#[tokio::test]
async fn rule_apply_rolls_back_when_the_queue_insert_fails() {
    use email_server::db::smart_rules::{self, RuleInput};
    let c = ctx();
    add(&c.state, 1, 10, "a@x.com", Container::NeedsAnswer);
    let rule = c
        .state
        .db
        .with_conn(|conn| {
            Ok(smart_rules::create(
                conn,
                &RuleInput {
                    name: "r".into(),
                    enabled: true,
                    conditions: serde_json::from_str(
                        r#"{"conditions":[{"field":"from","value":"a@x.com"}]}"#,
                    )
                    .unwrap(),
                    actions: vec![email_server::workflow::smart::Action::Move {
                        container: Container::Feed,
                    }],
                },
            )
            .unwrap())
        })
        .unwrap();
    fail_inserts(&c.state);
    let (st, body) = post(
        &c.app,
        &format!("/smart-rules/{}/apply", rule.id),
        "dry_run=0",
        false,
    )
    .await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(container_of(&c.state, 10), "needs-answer");
}
