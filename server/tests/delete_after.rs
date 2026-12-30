//! "Delete in…" routes, the `delete` / `delete_after` rule effects and the daily job.

mod common;
use common::{cookie, router};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{self, NewMessage, upsert_message};
use email_server::db::workflow as wf;
use email_server::db::{Container, Db};
use email_server::imap::ImapCommand;
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use email_server::workflow::smart::{Action, Effects};
use email_server::workflow::timers::delete_due;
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
    _imap_rx: mpsc::Receiver<ImapCommand>,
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
        _imap_rx: imap_rx,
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

fn labels(state: &AppState, id: i64) -> Vec<String> {
    state.db.with_conn(|c| wf::thread_labels(c, id)).unwrap()
}

fn thread(state: &AppState, id: i64) -> threads::ThreadRow {
    state
        .db
        .with_conn(|c| threads::get_thread(c, id))
        .unwrap()
        .unwrap()
}

fn trashed(state: &AppState, id: i64) -> bool {
    state
        .db
        .with_conn(|c| {
            c.query_row(
                "SELECT trashed_at IS NOT NULL FROM threads WHERE gm_thrid = ?1",
                [id],
                |r| r.get::<_, bool>(0),
            )
            .map_err(Into::into)
        })
        .unwrap()
}

#[tokio::test]
async fn delete_after_labels_archives_and_cancel_restores() {
    let c = ctx();
    add(&c.state, 1, 10, "a@x.com", Container::NeedsAnswer);
    let (st, body) = post(&c.app, "/threads/10/delete-after", "days=30", true).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["prev"], "needs-answer");
    let label = v["label"].as_str().unwrap().to_string();
    assert_eq!(label, format!("Delete/{}", v["date"].as_str().unwrap()));
    assert_eq!(thread(&c.state, 10).container, "done");
    let l = labels(&c.state, 10);
    assert!(
        l.contains(&"To be deleted".to_string()) && l.contains(&label),
        "{l:?}"
    );

    // Rescheduling replaces the date label.
    let (_, body) = post(&c.app, "/threads/10/delete-after", "days=60", true).await;
    let v2: serde_json::Value = serde_json::from_str(&body).unwrap();
    let l = labels(&c.state, 10);
    assert_eq!(
        l.iter().filter(|x| x.starts_with("Delete/")).count(),
        1,
        "{l:?}"
    );
    assert!(l.contains(&v2["label"].as_str().unwrap().to_string()));

    let (st, _) = post(
        &c.app,
        "/threads/10/delete-after",
        "cancel=1&restore=needs-answer",
        true,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(labels(&c.state, 10).is_empty());
    assert_eq!(thread(&c.state, 10).container, "needs-answer");

    let (st, _) = post(&c.app, "/threads/10/delete-after", "days=0", true).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, _) = post(&c.app, "/threads/99/delete-after", "days=3", true).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn bulk_delete_after_reports_previous_containers() {
    let c = ctx();
    add(&c.state, 1, 10, "a@x.com", Container::Feed);
    add(&c.state, 2, 11, "b@x.com", Container::NeedsAnswer);
    let (st, body) = post(&c.app, "/threads/delete-after", "ids=10,11,99&days=7", true).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["threads"], 2);
    assert_eq!(v["prev"]["10"], "feed");
    assert_eq!(v["prev"]["11"], "needs-answer");
    assert!(v["date"].is_string());
    let (_, body) = post(&c.app, "/threads/delete-after", "ids=10,11&cancel=1", true).await;
    assert!(body.contains("\"threads\":2"), "{body}");
    assert!(labels(&c.state, 10).is_empty());
}

#[tokio::test]
async fn daily_job_trashes_due_threads_only() {
    let c = ctx();
    add(&c.state, 1, 10, "a@x.com", Container::Feed);
    add(&c.state, 2, 11, "b@x.com", Container::Feed);
    add(&c.state, 3, 12, "c@x.com", Container::Feed);
    post(&c.app, "/threads/10/delete-after", "days=2", true).await;
    post(&c.app, "/threads/11/delete-after", "days=20", true).await;
    c.state
        .db
        .with_conn(|x| {
            x.execute(
                "INSERT INTO thread_labels (gm_thrid, label) VALUES (12, 'Delete/2020-13-45')",
                [],
            )?;
            Ok(())
        })
        .unwrap();
    let now = email_server::db::now_unix() + 3 * 86_400;
    assert_eq!(delete_due(&c.state, now).await.unwrap(), vec![10]);
    assert!(trashed(&c.state, 10));
    assert!(!trashed(&c.state, 11) && !trashed(&c.state, 12));
    assert!(delete_due(&c.state, now).await.unwrap().is_empty());
}

#[tokio::test]
async fn daily_job_removes_schedule_labels_of_trashed_threads() {
    let c = ctx();
    add(&c.state, 1, 10, "a@x.com", Container::Feed);
    post(&c.app, "/threads/10/delete-after", "days=2", true).await;
    assert!(!labels(&c.state, 10).is_empty());
    let now = email_server::db::now_unix() + 3 * 86_400;
    assert_eq!(delete_due(&c.state, now).await.unwrap(), vec![10]);
    assert!(trashed(&c.state, 10));
    assert!(
        labels(&c.state, 10).is_empty(),
        "{:?}",
        labels(&c.state, 10)
    );
}

#[tokio::test]
async fn rule_effects_delete_and_delete_after() {
    let c = ctx();
    add(&c.state, 1, 10, "a@x.com", Container::Feed);
    add(&c.state, 2, 11, "b@x.com", Container::Feed);
    let mut e = Effects::default();
    e.push(&Action::Delete);
    let a = c
        .state
        .db
        .with_conn(|x| wf::apply_effects(x, 10, &e))
        .unwrap()
        .unwrap();
    assert!(a.trashed && trashed(&c.state, 10));
    let mut e = Effects::default();
    e.push(&Action::DeleteAfter { days: 5 });
    c.state
        .db
        .with_conn(|x| wf::apply_effects(x, 11, &e))
        .unwrap();
    assert_eq!(thread(&c.state, 11).container, "done");
    assert!(
        labels(&c.state, 11)
            .iter()
            .any(|l| l.starts_with("Delete/"))
    );
    let j = serde_json::to_string(&Action::DeleteAfter { days: 30 }).unwrap();
    assert_eq!(j, r#"{"type":"delete_after","days":30}"#);
}

#[tokio::test]
async fn untrash_drops_due_schedule_labels_and_already_trashed_is_not_new() {
    let c = ctx();
    add(&c.state, 1, 10, "a@x.com", Container::Feed);
    post(&c.app, "/threads/10/delete-after", "days=1", true).await;
    c.state
        .db
        .with_conn(|x| {
            x.execute(
                "UPDATE thread_labels SET label = 'Delete/2020-01-01' WHERE label LIKE 'Delete/%'",
                [],
            )?;
            let l: String = x.query_row(
                "SELECT labels_json FROM messages WHERE gm_thrid = 10",
                [],
                |r| r.get(0),
            )?;
            let l = l.replace(
                &email_server::workflow::delete_after::label_for(email_server::db::now_unix(), 1),
                "Delete/2020-01-01",
            );
            x.execute(
                "UPDATE messages SET labels_json = ?1 WHERE gm_thrid = 10",
                [l],
            )?;
            Ok(())
        })
        .unwrap();
    let now = email_server::db::now_unix();
    assert_eq!(delete_due(&c.state, now).await.unwrap(), vec![10]);
    let (st, _) = post(&c.app, "/threads/10/untrash", "", true).await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        labels(&c.state, 10).is_empty(),
        "{:?}",
        labels(&c.state, 10)
    );
    assert!(delete_due(&c.state, now).await.unwrap().is_empty());
    assert!(!trashed(&c.state, 10));

    let mut e = Effects::default();
    e.push(&Action::Delete);
    let again = |s: &AppState| {
        s.db.with_conn(|x| wf::apply_effects(x, 10, &e))
            .unwrap()
            .unwrap()
    };
    assert!(again(&c.state).trashed);
    let a = again(&c.state);
    assert!(!a.trashed);
    let mut e2 = Effects::default();
    e2.push(&Action::DeleteAfter { days: 3 });
    let a = c
        .state
        .db
        .with_conn(|x| wf::apply_effects(x, 10, &e2))
        .unwrap()
        .unwrap();
    assert_eq!(a.container, Some(Container::Done));
}

#[tokio::test]
async fn daily_job_keeps_a_thread_that_got_mail_after_it_was_scheduled() {
    let c = ctx();
    add(&c.state, 1, 10, "a@x.com", Container::Feed);
    add(&c.state, 2, 11, "b@x.com", Container::Feed);
    post(&c.app, "/threads/10/delete-after", "days=2", true).await;
    post(&c.app, "/threads/11/delete-after", "days=2", true).await;
    // A reply lands in thread 10 after the owner scheduled it: Gmail gives the new message
    // no schedule label, so the owner never chose to delete it.
    add(&c.state, 3, 10, "friend@x.com", Container::Feed);
    let now = email_server::db::now_unix() + 3 * 86_400;
    assert_eq!(delete_due(&c.state, now).await.unwrap(), vec![11]);
    assert!(trashed(&c.state, 11));
    assert!(
        !trashed(&c.state, 10),
        "the new reply would have been deleted"
    );
    // The schedule is dropped (it would hide the reply's thread as "Deletes …" forever).
    assert!(
        labels(&c.state, 10)
            .iter()
            .all(|l| !l.starts_with("Delete/")),
        "{:?}",
        labels(&c.state, 10)
    );
    assert!(delete_due(&c.state, now).await.unwrap().is_empty());
    assert!(!trashed(&c.state, 10));
}
