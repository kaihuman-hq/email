//! Bulk actions: mark read / unread and report spam, each mirrored to Gmail.

mod common;
use common::{cookie, router, take_mutation};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{self, NewMessage, upsert_message};
use email_server::db::{Container, Db};
use email_server::imap::{ImapCommand, MoveDest};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use http_body_util::BodyExt;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

struct Ctx {
    app: Router,
    state: AppState,
    imap_rx: mpsc::Receiver<ImapCommand>,
}

fn ctx(delay_secs: u64) -> Ctx {
    let toml = format!(
        "[server]\nauth_token_env = \"PATH\"\n[gmail]\nusername = \"me@gmail.com\"\n\
         [workflow]\ntrash_delay_secs = {delay_secs}\n"
    );
    let cfg = Arc::new(Config::from_toml_str(&toml).unwrap());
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

fn add(state: &AppState, msgid: i64, thrid: i64, read: bool) {
    state
        .db
        .with_conn(|conn| {
            let m = NewMessage {
                gm_msgid: msgid,
                gm_thrid: thrid,
                imap_uid: msgid as u32,
                message_id_header: format!("<m{msgid}@x>"),
                from_addr: "a@x.com".into(),
                subject: format!("subject {msgid}"),
                body_text: "hello".into(),
                is_read: read,
                received_at: 1_700_000_000 + msgid,
                ..Default::default()
            };
            upsert_message(conn, &m, Container::Feed)?;
            Ok(())
        })
        .unwrap();
}

async fn post(app: &Router, uri: &str, form: &str) -> (StatusCode, Option<String>, String) {
    let req = Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::COOKIE, cookie())
        .header("hx-request", "true")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(form.to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let trigger = res
        .headers()
        .get("hx-trigger")
        .map(|v| v.to_str().unwrap().to_string());
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (status, trigger, String::from_utf8_lossy(&body).into_owned())
}

fn unread(state: &AppState, id: i64) -> i64 {
    state
        .db
        .with_conn(|c| threads::get_thread(c, id))
        .unwrap()
        .unwrap()
        .unread_count
}

async fn next_cmd(state: &AppState, rx: &mut mpsc::Receiver<ImapCommand>) -> ImapCommand {
    let end = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(cmd) = take_mutation(state, rx) {
            return cmd;
        }
        assert!(tokio::time::Instant::now() < end, "no IMAP command");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn read_and_unread_flip_state_and_mirror_seen() {
    let mut c = ctx(10);
    add(&c.state, 1, 10, false);
    add(&c.state, 2, 10, true);
    add(&c.state, 3, 10, false);
    assert_eq!(unread(&c.state, 10), 2);

    let (st, trig, body) = post(&c.app, "/threads/10/read", "value=true").await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(trig.as_deref(), Some("mail-changed"));
    assert_eq!(unread(&c.state, 10), 0);
    match take_mutation(&c.state, &mut c.imap_rx).expect("no SetFlags") {
        ImapCommand::SetFlags { uids, add, remove } => {
            assert_eq!(uids, vec![1, 3]);
            assert_eq!(add, vec!["\\Seen".to_string()]);
            assert!(remove.is_empty());
        }
        other => panic!("unexpected {other:?}"),
    }
    // Already read: nothing to mirror.
    let (st, _, _) = post(&c.app, "/threads/10/read", "value=true").await;
    assert_eq!(st, StatusCode::OK);
    assert!(take_mutation(&c.state, &mut c.imap_rx).is_none());

    // Unread: only the latest message loses \Seen.
    let (st, _, body) = post(&c.app, "/threads/10/read", "value=false").await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(unread(&c.state, 10), 1);
    match next_cmd(&c.state, &mut c.imap_rx).await {
        ImapCommand::SetFlags { uids, add, remove } => {
            assert_eq!(uids, vec![3]);
            assert!(add.is_empty());
            assert_eq!(remove, vec!["\\Seen".to_string()]);
        }
        other => panic!("unexpected {other:?}"),
    }
    // The row shows unread in the list.
    let list = c
        .state
        .db
        .with_conn(|x| threads::list_container(x, Container::Feed, 10, 0))
        .unwrap();
    assert_eq!(list[0].unread_count, 1);

    // Exact undo of a mark read: the listed UIDs become unread again.
    post(&c.app, "/threads/10/read", "value=true").await;
    let _ = next_cmd(&c.state, &mut c.imap_rx).await;
    let (st, _, body) = post(&c.app, "/threads/10/read", "value=false&uid=1&uid=3").await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(unread(&c.state, 10), 2);
    match next_cmd(&c.state, &mut c.imap_rx).await {
        ImapCommand::SetFlags { uids, remove, .. } => {
            assert_eq!(uids, vec![1, 3]);
            assert_eq!(remove, vec!["\\Seen".to_string()]);
        }
        other => panic!("unexpected {other:?}"),
    }

    let (st, _, _) = post(&c.app, "/threads/10/read", "value=maybe").await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, _, _) = post(&c.app, "/threads/999/read", "value=true").await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn spam_moves_to_junk_after_window() {
    let mut c = ctx(0);
    add(&c.state, 1, 10, true);
    add(&c.state, 2, 10, false);
    let (st, trig, body) = post(&c.app, "/threads/10/spam", "").await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(trig.as_deref(), Some("mail-changed"));
    match next_cmd(&c.state, &mut c.imap_rx).await {
        ImapCommand::MoveOut {
            gm_thrid,
            uids,
            dest,
            ack,
        } => {
            assert_eq!((gm_thrid, uids, dest), (10, vec![1, 2], MoveDest::Junk));
            ack.send(Ok(())).unwrap();
        }
        other => panic!("unexpected {other:?}"),
    }
    for _ in 0..100 {
        if c.state
            .db
            .with_conn(|x| threads::get_thread(x, 10))
            .unwrap()
            .is_none()
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("spam thread not removed locally");
}

#[tokio::test]
async fn spam_undo_within_window_sends_nothing() {
    let mut c = ctx(1);
    add(&c.state, 1, 10, true);
    let (st, _, _) = post(&c.app, "/threads/10/spam", "").await;
    assert_eq!(st, StatusCode::OK);
    let list = |c: &Ctx| {
        c.state
            .db
            .with_conn(|x| threads::list_container(x, Container::Feed, 10, 0))
            .unwrap()
            .len()
    };
    assert_eq!(list(&c), 0, "spam thread still listed");
    let (st, _, _) = post(&c.app, "/threads/10/untrash", "").await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(list(&c), 1);
    tokio::time::sleep(Duration::from_millis(2300)).await;
    assert!(
        take_mutation(&c.state, &mut c.imap_rx).is_none(),
        "undone spam reached Gmail"
    );
    // A later delete goes to Trash, not Junk (the undo forgot the destination).
    let mut c2 = ctx(0);
    add(&c2.state, 1, 10, true);
    post(&c2.app, "/threads/10/spam", "").await;
    // A failed commit stays undoable; undo forgets the spam destination.
    match next_cmd(&c2.state, &mut c2.imap_rx).await {
        ImapCommand::MoveOut { dest, ack, .. } => {
            assert_eq!(dest, MoveDest::Junk);
            ack.send(Err("offline".into())).unwrap();
        }
        other => panic!("unexpected {other:?}"),
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    let (st, _, _) = post(&c2.app, "/threads/10/untrash", "").await;
    assert_eq!(st, StatusCode::OK);
    post(&c2.app, "/threads/10/trash", "").await;
    match next_cmd(&c2.state, &mut c2.imap_rx).await {
        ImapCommand::MoveOut { dest, ack, .. } => {
            assert_eq!(dest, MoveDest::Trash);
            ack.send(Ok(())).unwrap();
        }
        other => panic!("unexpected {other:?}"),
    }
}
