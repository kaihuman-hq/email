//! Delete (trash) tests: hidden from every list at once, moved to Gmail Trash after the
//! undo window, then removed locally; failed commits are retried by the sweep.

mod common;
use common::{cookie, router};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{self, NewMessage, upsert_message};
use email_server::db::workflow as wf;
use email_server::db::{Container, Db};
use email_server::imap::{ImapCommand, MoveDest};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use email_server::workflow::Group;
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

fn add(state: &AppState, msgid: i64, thrid: i64, from: &str, c: Container, labels: &[&str]) {
    state
        .db
        .with_conn(|conn| {
            let m = NewMessage {
                gm_msgid: msgid,
                gm_thrid: thrid,
                imap_uid: msgid as u32,
                message_id_header: format!("<m{msgid}@x>"),
                from_addr: from.into(),
                subject: format!("zebra subject {msgid}"),
                body_text: "hello zebra".into(),
                labels: labels.iter().map(|s| s.to_string()).collect(),
                received_at: 1_700_000_000 + msgid,
                ..Default::default()
            };
            upsert_message(conn, &m, c)?;
            Ok(())
        })
        .unwrap();
}

struct Res {
    status: StatusCode,
    trigger: Option<String>,
    body: String,
}

async fn call(app: &Router, method: &str, uri: &str, json: bool) -> Res {
    let mut req = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::COOKIE, cookie())
        .header("hx-request", "true");
    if json {
        req = req.header(header::ACCEPT, "application/json");
    }
    let res = app
        .clone()
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let trigger = res
        .headers()
        .get("hx-trigger")
        .map(|v| v.to_str().unwrap().to_string());
    let body = res.into_body().collect().await.unwrap().to_bytes();
    Res {
        status,
        trigger,
        body: String::from_utf8_lossy(&body).into_owned(),
    }
}

/// Every place a thread can show up, as a list of the thread ids found there.
async fn visible(c: &Ctx, id: i64) -> Vec<&'static str> {
    let row = format!("data-thrid=\"{id}\"");
    let mut out = Vec::new();
    for (name, uri) in [
        ("feed", "/containers/feed"),
        ("screener", "/containers/screener"),
        ("needs", "/view/needs-action"),
        ("label", "/view/label?label=Work"),
        ("search", "/search?q=zebra"),
    ] {
        if call(&c.app, "GET", uri, false).await.body.contains(&row) {
            out.push(name);
        }
    }
    let (groups, gthreads, needs, labels, label_threads, counts, search) = c
        .state
        .db
        .with_conn(|x| {
            Ok((
                wf::list_groups(x, None)?,
                wf::group_threads(x, "github:o/r", None, 50)?,
                wf::needs_action_threads(x, 50)?,
                wf::list_labels(x)?,
                wf::label_threads(x, "Work", 50)?,
                threads::container_counts(x)?,
                threads::search(x, "zebra", 50)?,
            ))
        })
        .unwrap();
    if groups.iter().any(|g| g.threads > 0) {
        out.push("groups");
    }
    if gthreads.iter().any(|t| t.thread.gm_thrid == id) {
        out.push("group_threads");
    }
    if needs.iter().any(|t| t.thread.gm_thrid == id) {
        out.push("needs_db");
    }
    if labels.iter().any(|l| l.name == "Work" && l.threads > 0) {
        out.push("label_count");
    }
    if label_threads.iter().any(|t| t.thread.gm_thrid == id) {
        out.push("label_threads");
    }
    if counts.iter().any(|(_, n)| *n > 0) {
        out.push("counts");
    }
    if search.iter().any(|h| h.thread.gm_thrid == id) {
        out.push("search_db");
    }
    out
}

#[tokio::test]
async fn trash_hides_everywhere_and_untrash_restores() {
    let c = ctx(3600);
    add(&c.state, 1, 10, "n@github.com", Container::Feed, &["Work"]);
    add(&c.state, 2, 10, "n@github.com", Container::Feed, &["Work"]);
    let g = Group {
        kind: "github".into(),
        key: "github:o/r".into(),
        title: "o/r".into(),
    };
    c.state
        .db
        .with_conn(|x| {
            wf::set_group(x, 10, Some(&g))?;
            wf::set_needs_action(x, 10, true)?;
            Ok(())
        })
        .unwrap();
    add(&c.state, 3, 20, "new@x.com", Container::Screener, &[]);

    let all = vec![
        "feed",
        "needs",
        "label",
        "search",
        "groups",
        "group_threads",
        "needs_db",
        "label_count",
        "label_threads",
        "counts",
        "search_db",
    ];
    assert_eq!(visible(&c, 10).await, all);
    let sidebar = call(&c.app, "GET", "/sidebar", false).await.body;

    let r = call(&c.app, "POST", "/threads/10/trash", false).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.trigger.as_deref(), Some("mail-changed"));
    // Thread 20 still counts; thread 10 is gone from everything else.
    let left: Vec<_> = visible(&c, 10).await;
    assert_eq!(left, vec!["counts"], "trashed thread still visible");
    assert_ne!(call(&c.app, "GET", "/sidebar", false).await.body, sidebar);

    let r = call(&c.app, "POST", "/threads/20/trash", false).await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(
        !call(&c.app, "GET", "/containers/screener", false)
            .await
            .body
            .contains("data-thrid=\"20\"")
    );
    assert!(visible(&c, 10).await.is_empty());

    let r = call(&c.app, "POST", "/threads/10/untrash", false).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.trigger.as_deref(), Some("mail-changed"));
    assert_eq!(visible(&c, 10).await, all);
    assert_eq!(
        call(&c.app, "POST", "/threads/999/trash", false)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&c.app, "POST", "/threads/999/untrash", false)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
}

async fn wait_gone(state: &AppState, id: i64) -> bool {
    for _ in 0..100 {
        if state
            .db
            .with_conn(|x| threads::get_thread(x, id))
            .unwrap()
            .is_none()
        {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    false
}

async fn next_cmd(rx: &mut mpsc::Receiver<ImapCommand>) -> ImapCommand {
    tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .expect("no IMAP command")
        .expect("channel closed")
}

#[tokio::test]
async fn trash_commits_to_gmail_after_window() {
    let mut c = ctx(0);
    add(
        &c.state,
        1,
        10,
        "a@x.com",
        Container::NeedsAnswer,
        &["Work"],
    );
    add(&c.state, 2, 10, "a@x.com", Container::NeedsAnswer, &[]);
    add(&c.state, 3, 30, "b@x.com", Container::NeedsAnswer, &[]);
    let r = call(&c.app, "POST", "/threads/10/trash", true).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    match next_cmd(&mut c.imap_rx).await {
        ImapCommand::MoveOut {
            gm_thrid,
            uids,
            dest,
            ack,
        } => {
            assert_eq!((gm_thrid, uids, dest), (10, vec![1, 2], MoveDest::Trash));
            ack.send(Ok(())).unwrap();
        }
        other => panic!("unexpected {other:?}"),
    }
    assert!(wait_gone(&c.state, 10).await, "thread not removed locally");
    let (msgs, labels, hits) = c
        .state
        .db
        .with_conn(|x| {
            Ok((
                threads::thread_messages(x, 10)?.len(),
                wf::thread_labels(x, 10)?.len(),
                threads::search(x, "zebra", 10)?,
            ))
        })
        .unwrap();
    assert_eq!((msgs, labels), (0, 0));
    assert_eq!(
        hits.iter().map(|h| h.thread.gm_thrid).collect::<Vec<_>>(),
        vec![30]
    );
    // Too late to undo: Gmail already has it in Trash.
    let r = call(&c.app, "POST", "/threads/10/untrash", false).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert!(r.body.contains("Trash"), "{}", r.body);
    assert!(c.imap_rx.try_recv().is_err());
}

#[tokio::test]
async fn untrash_within_window_sends_nothing() {
    let mut c = ctx(1);
    add(&c.state, 1, 10, "a@x.com", Container::Feed, &[]);
    assert_eq!(
        call(&c.app, "POST", "/threads/10/trash", false)
            .await
            .status,
        StatusCode::OK
    );
    assert_eq!(
        call(&c.app, "POST", "/threads/10/untrash", false)
            .await
            .status,
        StatusCode::OK
    );
    tokio::time::sleep(Duration::from_millis(2300)).await;
    assert!(c.imap_rx.try_recv().is_err(), "undone trash reached Gmail");
    assert!(
        call(&c.app, "GET", "/containers/feed", false)
            .await
            .body
            .contains("data-thrid=\"10\"")
    );
    // Nothing due either.
    assert_eq!(email_server::trash::sweep(&c.state).await, 0);
}

#[tokio::test]
async fn failed_commit_is_retried_by_sweep() {
    let mut c = ctx(0);
    add(&c.state, 5, 50, "a@x.com", Container::Feed, &[]);
    call(&c.app, "POST", "/threads/50/trash", false).await;
    match next_cmd(&mut c.imap_rx).await {
        ImapCommand::MoveOut { ack, .. } => ack.send(Err("imap offline".into())).unwrap(),
        other => panic!("unexpected {other:?}"),
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    // Still stored and still hidden; undo is still possible after a failure.
    let t = c
        .state
        .db
        .with_conn(|x| threads::get_thread(x, 50))
        .unwrap();
    assert!(t.is_some());
    assert!(
        !call(&c.app, "GET", "/containers/feed", false)
            .await
            .body
            .contains("data-thrid=\"50\"")
    );

    let state = c.state.clone();
    let sweep = tokio::spawn(async move { email_server::trash::sweep(&state).await });
    match next_cmd(&mut c.imap_rx).await {
        ImapCommand::MoveOut {
            gm_thrid,
            uids,
            dest,
            ack,
        } => {
            assert_eq!((gm_thrid, uids, dest), (50, vec![5], MoveDest::Trash));
            ack.send(Ok(())).unwrap();
        }
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(sweep.await.unwrap(), 1);
    assert!(wait_gone(&c.state, 50).await);
}

/// Trash threads directly (no scheduled commit), so only the sweep sends MoveOut.
fn trash_quietly(state: &AppState, ids: &[i64]) {
    state
        .db
        .with_conn(|x| {
            for id in ids {
                assert!(email_server::db::trash::trash(x, *id)?);
            }
            Ok(())
        })
        .unwrap();
}

async fn ack_move(rx: &mut mpsc::Receiver<ImapCommand>, res: Result<(), String>) -> i64 {
    match next_cmd(rx).await {
        ImapCommand::MoveOut { gm_thrid, ack, .. } => {
            ack.send(res).unwrap();
            gm_thrid
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn sweep_continues_past_a_failing_thread() {
    let mut c = ctx(0);
    add(&c.state, 1, 10, "a@x.com", Container::Feed, &[]);
    add(&c.state, 2, 20, "a@x.com", Container::Feed, &[]);
    trash_quietly(&c.state, &[10, 20]);
    let state = c.state.clone();
    let sweep = tokio::spawn(async move { email_server::trash::sweep(&state).await });
    let first = ack_move(&mut c.imap_rx, Err("UID MOVE to [Gmail]/Trash: NO".into())).await;
    let second = ack_move(&mut c.imap_rx, Ok(())).await;
    assert_ne!(first, second);
    assert_eq!(sweep.await.unwrap(), 1);
}

#[tokio::test]
async fn sweep_stops_when_imap_is_offline() {
    let mut c = ctx(0);
    add(&c.state, 1, 10, "a@x.com", Container::Feed, &[]);
    add(&c.state, 2, 20, "a@x.com", Container::Feed, &[]);
    trash_quietly(&c.state, &[10, 20]);
    let state = c.state.clone();
    let sweep = tokio::spawn(async move { email_server::trash::sweep(&state).await });
    ack_move(&mut c.imap_rx, Err(email_server::imap::IMAP_OFFLINE.into())).await;
    assert_eq!(sweep.await.unwrap(), 0);
    assert!(c.imap_rx.try_recv().is_err(), "kept going while offline");
}

#[tokio::test]
async fn reply_arriving_during_the_move_survives() {
    let mut c = ctx(0);
    add(&c.state, 1, 10, "a@x.com", Container::Feed, &[]);
    call(&c.app, "POST", "/threads/10/trash", false).await;
    match next_cmd(&mut c.imap_rx).await {
        ImapCommand::MoveOut { uids, ack, .. } => {
            assert_eq!(uids, vec![1]);
            // Ingested while the move is in flight (not part of the claim).
            add(&c.state, 2, 10, "me@gmail.com", Container::Feed, &[]);
            ack.send(Ok(())).unwrap();
        }
        other => panic!("unexpected {other:?}"),
    }
    for _ in 0..100 {
        let n = c
            .state
            .db
            .with_conn(|x| threads::thread_messages(x, 10))
            .unwrap()
            .len();
        if n < 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let left = c
        .state
        .db
        .with_conn(|x| threads::thread_messages(x, 10))
        .unwrap();
    assert_eq!(left.iter().map(|m| m.gm_msgid).collect::<Vec<_>>(), vec![2]);
    assert!(
        call(&c.app, "GET", "/containers/feed", false)
            .await
            .body
            .contains("data-thrid=\"10\"")
    );
}

/// A full IMAP channel must not hold the commit: it returns at once, the write-ahead move row
/// stays (and the claim, so no undo races it), and the next sweep finishes the move.
#[tokio::test]
async fn full_channel_does_not_block_commit_and_keeps_the_job() {
    use email_server::db::imap_jobs;
    let mut c = ctx(0);
    // Same state, but a channel of one slot that is already full and has no consumer.
    let (tx, mut rx) = mpsc::channel(1);
    tx.try_send(ImapCommand::Wake).unwrap();
    let state = AppState {
        imap_tx: tx,
        ..c.state.clone()
    };
    add(&state, 5, 50, "a@x.com", Container::Feed, &[]);
    trash_quietly(&state, &[50]);

    let r = tokio::time::timeout(
        Duration::from_secs(5),
        email_server::trash::commit(&state, 50),
    )
    .await
    .expect("commit must not wait on a full channel");
    assert!(
        matches!(r, Err(email_server::trash::CommitError::Queued(_))),
        "{r:?}"
    );
    let rows = state.db.with_conn(|x| imap_jobs::count(x)).unwrap();
    assert_eq!(rows, 1, "the move row survives");
    // Claimed: the undo cannot race the pending move.
    let u = state
        .db
        .with_conn(|x| email_server::db::trash::untrash(x, 50))
        .unwrap();
    assert_eq!(u, email_server::db::trash::Untrash::Committed);

    // A consumer drains the channel; the sweep re-claims, re-puts and finishes.
    assert!(matches!(rx.recv().await, Some(ImapCommand::Wake)));
    let s2 = state.clone();
    let sweep = tokio::spawn(async move { email_server::trash::sweep(&s2).await });
    loop {
        match rx.recv().await.unwrap() {
            ImapCommand::MoveOut { ack, .. } => {
                ack.send(Ok(())).unwrap();
                break;
            }
            ImapCommand::Wake => {}
            other => panic!("unexpected {other:?}"),
        }
    }
    assert_eq!(sweep.await.unwrap(), 1);
    assert!(wait_gone(&state, 50).await);
    let _ = &mut c;
}
