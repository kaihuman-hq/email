//! Thread state routes and timers (docs/workflow-api.md, "Thread state"): in-memory DB,
//! fake IMAP worker.

mod common;
use common::{cookie, router};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::now_unix;
use email_server::db::thread_state;
use email_server::db::threads::{self, NewMessage, upsert_message};
use email_server::db::workflow as wf;
use email_server::db::{Container, Db};
use email_server::imap::ImapCommand;
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use email_server::workflow::timers;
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

fn add_at(state: &AppState, msgid: i64, thrid: i64, from: &str, c: Container, at: i64) {
    state
        .db
        .with_conn(|conn| {
            let m = NewMessage {
                gm_msgid: msgid,
                gm_thrid: thrid,
                imap_uid: msgid as u32,
                message_id_header: format!("<m{msgid}@x>"),
                from_addr: from.into(),
                subject: format!("subject {msgid}"),
                body_text: "hello".into(),
                labels: vec!["\\Inbox".into()],
                received_at: at,
                ..Default::default()
            };
            upsert_message(conn, &m, c)?;
            Ok(())
        })
        .unwrap();
}

fn add(state: &AppState, msgid: i64, thrid: i64, from: &str, c: Container) {
    add_at(state, msgid, thrid, from, c, 1_700_000_000 + msgid);
}

async fn send(app: &Router, mut req: Request<Body>, json: bool) -> (StatusCode, String) {
    req.headers_mut()
        .insert(header::COOKIE, cookie().parse().unwrap());
    if json {
        req.headers_mut()
            .insert(header::ACCEPT, "application/json".parse().unwrap());
    }
    let res = app.clone().oneshot(req).await.unwrap();
    let st = res.status();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (st, String::from_utf8_lossy(&body).into_owned())
}

fn get(uri: &str) -> Request<Body> {
    Request::get(uri).body(Body::empty()).unwrap()
}

fn form(uri: &str, body: &str) -> Request<Body> {
    Request::post(uri)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn json(body: &str) -> serde_json::Value {
    serde_json::from_str(body).unwrap_or_else(|e| panic!("{e}: {body}"))
}

fn container(state: &AppState, thrid: i64) -> String {
    state
        .db
        .with_conn(|c| Ok(threads::get_thread(c, thrid)?.unwrap().container))
        .unwrap()
}

fn drain(state: &AppState, rx: &mut mpsc::Receiver<ImapCommand>) -> Vec<ImapCommand> {
    let mut v = Vec::new();
    while let Some(c) = common::take_mutation(state, rx) {
        v.push(c);
    }
    v
}

fn labels_added(cmds: &[ImapCommand]) -> Vec<String> {
    cmds.iter()
        .flat_map(|c| match c {
            ImapCommand::SetLabels { add, .. } => add.clone(),
            _ => vec![],
        })
        .collect()
}

#[tokio::test]
async fn snooze_validates_moves_and_unsnoozes() {
    let mut c = ctx();
    add(&c.state, 1, 10, "a@x.com", Container::Waiting);
    let soon = now_unix() + 3600;

    let past = form("/threads/10/snooze", "until=5");
    assert_eq!(send(&c.app, past, false).await.0, StatusCode::BAD_REQUEST);
    let junk = form("/threads/10/snooze", "until=abc");
    assert!(send(&c.app, junk, false).await.0.is_client_error());
    let nf = form("/threads/99/snooze", &format!("until={soon}"));
    assert_eq!(send(&c.app, nf, false).await.0, StatusCode::NOT_FOUND);
    assert!(drain(&c.state, &mut c.imap_rx).is_empty());

    let ok = form("/threads/10/snooze", &format!("until={soon}"));
    let (st, body) = send(&c.app, ok, true).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(json(&body)["snoozed_until"], soon);
    assert_eq!(container(&c.state, 10), "done");
    let cmds = drain(&c.state, &mut c.imap_rx);
    assert!(
        labels_added(&cmds).contains(&"Snoozed".to_string()),
        "{cmds:?}"
    );

    let (_, html) = send(&c.app, get("/view/snoozed"), false).await;
    assert!(
        html.contains("subject 1") && html.contains("Snoozed"),
        "{html}"
    );
    let (_, chips) = send(&c.app, get("/threads/10/state"), false).await;
    assert!(
        chips.contains("Snoozed until") && chips.contains("data-ts"),
        "{chips}"
    );

    let (st, _) = send(&c.app, form("/threads/10/unsnooze", ""), true).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(container(&c.state, 10), "waiting");
    let (_, html) = send(&c.app, get("/view/snoozed"), false).await;
    assert!(!html.contains("subject 1"), "{html}");
    let (_, chips) = send(&c.app, get("/threads/10/state"), false).await;
    assert!(!chips.contains("Snoozed until"));

    // until=0 clears too.
    send(
        &c.app,
        form("/threads/10/snooze", &format!("until={soon}")),
        false,
    )
    .await;
    send(&c.app, form("/threads/10/snooze", "until=0"), false).await;
    assert_eq!(container(&c.state, 10), "waiting");
}

#[tokio::test]
async fn timer_wakes_due_snoozes() {
    let mut c = ctx();
    add(&c.state, 1, 10, "a@x.com", Container::Feed);
    add(&c.state, 2, 20, "a@x.com", Container::Feed);
    let now = now_unix();
    c.state
        .db
        .with_conn(|x| {
            thread_state::snooze(x, 10, now + 100)?;
            thread_state::snooze(x, 20, now + 9_000)?;
            Ok(())
        })
        .unwrap();
    assert_eq!(timers::tick(&c.state, now + 99).await, 0);
    assert_eq!(timers::tick(&c.state, now + 100).await, 1);
    assert_eq!(container(&c.state, 10), "feed");
    assert_eq!(container(&c.state, 20), "done");
    let needs = c
        .state
        .db
        .with_conn(|x| Ok(wf::thread_info(x, 10)?.unwrap().needs_action))
        .unwrap();
    assert!(needs);
    let cmds = drain(&c.state, &mut c.imap_rx);
    assert!(
        cmds.iter()
            .any(|m| matches!(m, ImapCommand::SetLabels { remove, .. }
            if remove.contains(&"Snoozed".to_string()))),
        "{cmds:?}"
    );
    assert_eq!(timers::tick(&c.state, now + 100).await, 0);
}

fn state_of(state: &AppState, thrid: i64) -> thread_state::ThreadState {
    state
        .db
        .with_conn(|c| Ok(thread_state::get(c, thrid)?.unwrap()))
        .unwrap()
}

#[tokio::test]
async fn reminder_route_and_timer() {
    let mut c = ctx();
    let t0 = now_unix() - 1000;
    add_at(&c.state, 1, 10, "a@x.com", Container::Waiting, t0);
    add_at(&c.state, 2, 20, "a@x.com", Container::Waiting, t0);
    let at = now_unix() + 3600;

    let bad = form("/threads/10/remind", "at=5");
    assert_eq!(send(&c.app, bad, false).await.0, StatusCode::BAD_REQUEST);
    let nf = form("/threads/99/remind", &format!("at={at}"));
    assert_eq!(send(&c.app, nf, false).await.0, StatusCode::NOT_FOUND);
    for id in [10, 20] {
        let ok = form(&format!("/threads/{id}/remind"), &format!("at={at}"));
        let (st, body) = send(&c.app, ok, true).await;
        assert_eq!(st, StatusCode::OK, "{body}");
        assert_eq!(json(&body)["remind_at"], at);
    }
    // Local only: nothing goes to Gmail.
    assert!(drain(&c.state, &mut c.imap_rx).is_empty());
    let (_, chips) = send(&c.app, get("/threads/10/state"), false).await;
    assert!(
        chips.contains("Reminder") && chips.contains("data-ts"),
        "{chips}"
    );

    // Thread 20 gets a reply after the reminder was set; 10 does not.
    add_at(
        &c.state,
        3,
        20,
        "a@x.com",
        Container::Waiting,
        now_unix() + 10,
    );
    assert_eq!(timers::tick(&c.state, at - 1).await, 0);
    assert_eq!(timers::tick(&c.state, at).await, 1);
    assert_eq!(container(&c.state, 10), "needs-answer");
    assert_eq!(container(&c.state, 20), "waiting");
    for id in [10, 20] {
        assert_eq!(state_of(&c.state, id).remind_at, None);
    }
    let needs = |id| {
        c.state
            .db
            .with_conn(|x| Ok(wf::thread_info(x, id)?.unwrap().needs_action))
            .unwrap()
    };
    assert!(needs(10) && !needs(20));

    // at=0 clears.
    send(
        &c.app,
        form("/threads/20/remind", &format!("at={at}")),
        false,
    )
    .await;
    send(&c.app, form("/threads/20/remind", "at=0"), false).await;
    assert_eq!(state_of(&c.state, 20).remind_at, None);
}

#[tokio::test]
async fn reply_form_sets_follow_up_reminder() {
    let c = ctx();
    add(&c.state, 1, 10, "a@x.com", Container::Waiting);
    let (_, html) = send(&c.app, get("/compose?thread=10"), false).await;
    assert!(html.contains("remind_days"), "{html}");
    let (_, html) = send(&c.app, get("/compose"), false).await;
    assert!(!html.contains("remind_days"));

    let body = "from=me%40a.com&to=a%40x.com&subject=Re&body=hi&thread=10&remind_days=3";
    let before = now_unix();
    let (st, out) = send(&c.app, form("/send", body), false).await;
    assert_eq!(st, StatusCode::OK, "{out}");
    let s = state_of(&c.state, 10);
    let at = s.remind_at.unwrap();
    assert!((before + 3 * 86_400..=now_unix() + 3 * 86_400).contains(&at));
    assert!(s.remind_set_at.unwrap() >= before);

    // No choice, no reminder.
    add(&c.state, 2, 20, "a@x.com", Container::Waiting);
    let body = "from=me%40a.com&to=a%40x.com&subject=Re&body=hi&thread=20&remind_days=";
    assert_eq!(
        send(&c.app, form("/send", body), false).await.0,
        StatusCode::OK
    );
    assert_eq!(state_of(&c.state, 20).remind_at, None);
}

#[tokio::test]
async fn mute_route_archives_and_labels() {
    let mut c = ctx();
    add(&c.state, 1, 10, "a@x.com", Container::NeedsAnswer);
    let bad = form("/threads/10/mute", "value=maybe");
    assert_eq!(send(&c.app, bad, false).await.0, StatusCode::BAD_REQUEST);
    let nf = form("/threads/99/mute", "value=true");
    assert_eq!(send(&c.app, nf, false).await.0, StatusCode::NOT_FOUND);

    let (st, body) = send(&c.app, form("/threads/10/mute", "value=true"), true).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(json(&body)["muted"], true);
    assert_eq!(container(&c.state, 10), "done");
    let cmds = drain(&c.state, &mut c.imap_rx);
    assert!(
        labels_added(&cmds).contains(&"Muted".to_string()),
        "{cmds:?}"
    );
    assert!(
        cmds.iter()
            .any(|m| matches!(m, ImapCommand::SetFlags { add, .. }
        if add.contains(&"\\Seen".to_string())))
    );
    let (_, chips) = send(&c.app, get("/threads/10/state"), false).await;
    assert!(chips.contains("Muted"), "{chips}");

    send(&c.app, form("/threads/10/mute", "value=false"), false).await;
    let cmds = drain(&c.state, &mut c.imap_rx);
    assert!(
        cmds.iter()
            .any(|m| matches!(m, ImapCommand::SetLabels { remove, .. }
        if remove.contains(&"Muted".to_string())))
    );
    assert!(!state_of(&c.state, 10).muted);
}

#[tokio::test]
async fn set_aside_route_flags_and_lists() {
    let mut c = ctx();
    add(&c.state, 1, 10, "a@x.com", Container::Feed);
    add(&c.state, 2, 20, "a@x.com", Container::Done);
    let bad = form("/threads/10/pin", "value=maybe");
    assert_eq!(send(&c.app, bad, false).await.0, StatusCode::BAD_REQUEST);
    let nf = form("/threads/99/pin", "value=true");
    assert_eq!(send(&c.app, nf, false).await.0, StatusCode::NOT_FOUND);

    let (_, html) = send(&c.app, get("/view/set-aside"), false).await;
    assert!(html.contains("Nothing set aside"), "{html}");
    for id in [10, 20] {
        let (st, body) = send(
            &c.app,
            form(&format!("/threads/{id}/pin"), "value=true"),
            true,
        )
        .await;
        assert_eq!(st, StatusCode::OK, "{body}");
        assert_eq!(json(&body)["pinned"], true);
    }
    // Containers are untouched; the star goes to the newest message.
    assert_eq!(container(&c.state, 10), "feed");
    let cmds = drain(&c.state, &mut c.imap_rx);
    for uid in [1u32, 2] {
        assert!(
            cmds.iter()
                .any(|m| matches!(m, ImapCommand::SetFlags { uids, add, .. }
                if uids == &[uid] && add.contains(&"\\Flagged".to_string()))),
            "{cmds:?}"
        );
    }
    let (_, html) = send(&c.app, get("/view/set-aside"), false).await;
    assert!(
        html.contains("subject 1") && html.contains("subject 2"),
        "{html}"
    );
    let (_, chips) = send(&c.app, get("/threads/10/state"), false).await;
    assert!(chips.contains("Set aside"), "{chips}");

    send(&c.app, form("/threads/10/pin", "value=false"), false).await;
    let cmds = drain(&c.state, &mut c.imap_rx);
    assert!(
        cmds.iter()
            .any(|m| matches!(m, ImapCommand::SetFlags { remove, .. }
        if remove.contains(&"\\Flagged".to_string())))
    );
    let (_, html) = send(&c.app, get("/view/set-aside"), false).await;
    assert!(
        !html.contains("subject 1") && html.contains("subject 2"),
        "{html}"
    );
}

#[tokio::test]
async fn todo_mark_view_and_complete() {
    let mut c = ctx();
    add(&c.state, 1, 10, "a@x.com", Container::Waiting);
    add(&c.state, 2, 11, "a@x.com", Container::Feed);
    add(&c.state, 3, 12, "a@x.com", Container::Feed);

    // Via /todo.
    let nf = form("/threads/99/todo", "value=true");
    assert_eq!(send(&c.app, nf, false).await.0, StatusCode::NOT_FOUND);
    let (st, body) = send(&c.app, form("/threads/10/todo", "value=true"), true).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(json(&body)["todo"], true);
    assert_eq!(container(&c.state, 10), "done");
    assert!(labels_added(&drain(&c.state, &mut c.imap_rx)).contains(&"To do".to_string()));
    let (_, chips) = send(&c.app, get("/threads/10/state"), false).await;
    assert!(chips.contains("To do"), "{chips}");

    // Via the pseudo container; JSON answer carries `previous`.
    let (st, body) = send(
        &c.app,
        form("/threads/11/container", "container=todo"),
        true,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(json(&body)["previous"], "feed");
    assert_eq!(container(&c.state, 11), "done");

    let (_, html) = send(&c.app, get("/view/todos"), false).await;
    assert!(
        html.contains("subject 1") && html.contains("subject 2"),
        "{html}"
    );
    assert!(!html.contains("subject 3"), "{html}");
    assert!(html.contains(r#"data-container="todo""#), "{html}");
    let (_, thread) = send(
        &c.app,
        Request::get("/threads/10")
            .header("hx-request", "true")
            .body(Body::empty())
            .unwrap(),
        false,
    )
    .await;
    assert!(thread.contains(r#"data-container="todo""#), "{thread}");
    let (_, side) = send(&c.app, get("/sidebar"), false).await;
    assert!(side.contains("#todos") && side.contains("To do"), "{side}");

    // Moving to done completes; another container leaves To do.
    let (st, _) = send(
        &c.app,
        form("/threads/10/container", "container=done"),
        true,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = send(
        &c.app,
        form("/threads/11/container", "container=waiting"),
        true,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(container(&c.state, 11), "waiting");
    let (_, html) = send(&c.app, get("/view/todos"), false).await;
    assert!(
        !html.contains("subject 1") && !html.contains("subject 2"),
        "{html}"
    );
    assert!(html.contains("Nothing to do"), "{html}");

    // Put back.
    send(&c.app, form("/threads/12/todo", "value=true"), false).await;
    send(&c.app, form("/threads/12/todo", "value=false"), false).await;
    assert_eq!(container(&c.state, 12), "feed");
}

#[tokio::test]
async fn todo_undo_keeps_prev_and_is_todo_search_matches_the_view() {
    let mut c = ctx();
    add(&c.state, 1, 10, "a@x.com", Container::Feed);
    add(&c.state, 2, 11, "a@x.com", Container::Feed);
    send(&c.app, form("/threads/10/todo", "value=true"), true).await;
    let (_, body) = send(&c.app, get("/threads/10/state"), true).await;
    assert_eq!(json(&body)["todo_prev"], "feed");
    // Complete, then undo with the earlier container.
    send(&c.app, form("/threads/10/todo", "value=false"), true).await;
    assert_eq!(container(&c.state, 10), "feed");
    let (st, body) = send(
        &c.app,
        form("/threads/10/todo", "value=true&prev=feed"),
        true,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(json(&body)["todo_prev"], "feed");
    let _ = drain(&c.state, &mut c.imap_rx);
    let (_, view) = send(&c.app, get("/view/todos"), false).await;
    let (_, found) = send(&c.app, get("/search?q=is%3Atodo"), false).await;
    assert!(view.contains("subject 1") && !view.contains("subject 2"));
    assert!(
        found.contains("subject 1") && !found.contains("subject 2"),
        "{found}"
    );
}
