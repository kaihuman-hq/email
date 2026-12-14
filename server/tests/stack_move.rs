//! Whole-stack move / delete (`POST /groups/move`, `/groups/trash`, `/groups/rule`):
//! every thread of the stack, Gmail mirroring, the stack rule and its undo data.

mod common;
use common::router;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::smart_rules;
use email_server::db::threads::{self, NewMessage, upsert_message};
use email_server::db::workflow as wf;
use email_server::db::{Container, Db};
use email_server::imap::client::FetchedMessage;
use email_server::imap::{ImapCommand, sync};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use email_server::workflow::Group;
use http_body_util::BodyExt;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

const CFG: &str = "[server]\nauth_token_env = \"PATH\"\n[gmail]\nusername = \"me@gmail.com\"\n\
                   [workflow]\ntrash_delay_secs = 3600\n";

struct Ctx {
    app: Router,
    state: AppState,
    imap_rx: mpsc::Receiver<ImapCommand>,
}

fn ctx() -> Ctx {
    let cfg = Arc::new(Config::from_toml_str(CFG).unwrap());
    let (ui_tx, _) = broadcast::channel(64);
    let (imap_tx, imap_rx) = mpsc::channel(1024);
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

fn add(state: &AppState, n: i64, key: &str, c: Container) {
    state
        .db
        .with_conn(|conn| {
            let m = NewMessage {
                gm_msgid: n,
                gm_thrid: n,
                imap_uid: n as u32,
                message_id_header: format!("<m{n}@x>"),
                from_addr: "n@github.com".into(),
                subject: format!("subject {n}"),
                body_text: "hello".into(),
                labels: vec!["\\Inbox".into()],
                received_at: 1_700_000_000 + n,
                ..Default::default()
            };
            upsert_message(conn, &m, c)?;
            wf::set_group(
                conn,
                n,
                Some(&Group {
                    kind: "github".into(),
                    key: key.into(),
                    title: key.trim_start_matches("github:").into(),
                }),
            )?;
            Ok(())
        })
        .unwrap();
}

async fn post(app: &Router, uri: &str, body: &str) -> (StatusCode, serde_json::Value) {
    let req = Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(header::COOKIE, common::cookie())
        .header(header::ACCEPT, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let st = res.status();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    let v = serde_json::from_slice(&b)
        .unwrap_or_else(|_| serde_json::Value::String(String::from_utf8_lossy(&b).into_owned()));
    (st, v)
}

fn trashed_at(x: &rusqlite::Connection, id: i64) -> rusqlite::Result<Option<i64>> {
    x.query_row(
        "SELECT trashed_at FROM threads WHERE gm_thrid = ?1",
        [id],
        |r| r.get(0),
    )
}

const KEY: &str = "github%3Ao%2Fr";

fn container(c: &Ctx, id: i64) -> String {
    c.state
        .db
        .with_conn(|x| Ok(threads::get_thread(x, id)?.unwrap().container))
        .unwrap()
}

fn stack_rules(c: &Ctx) -> Vec<smart_rules::SmartRule> {
    c.state.db.with_conn(|x| smart_rules::list(x)).unwrap()
}

#[tokio::test]
async fn move_whole_stack_beyond_a_page_mirrors_and_creates_rule() {
    let mut c = ctx();
    for n in 1..=230 {
        add(&c.state, n, "github:o/r", Container::NeedsAnswer);
    }
    add(&c.state, 999, "github:o/other", Container::NeedsAnswer);
    let (st, v) = post(&c.app, "/groups/move", &format!("key={KEY}&to=feed")).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["threads"], 230);
    assert_eq!(v["moved"].as_array().unwrap().len(), 230);
    assert_eq!(v["moved"][0]["previous"], "needs-answer");
    assert_eq!(v["title"], "o/r");
    assert_eq!(v["rule"]["created"], true);
    assert!(v["rule"]["previous"].is_null());
    assert_eq!(v["rule"]["name"], "Stack: o/r → Feed");
    for id in [1, 200, 230] {
        assert_eq!(container(&c, id), "feed");
    }
    assert_eq!(container(&c, 999), "needs-answer");
    // One merged SetLabels (or more) carrying every uid; Gmail gets `c/feed`.
    let mut uids = 0;
    while let Some(cmd) = common::take_mutation(&c.state, &mut c.imap_rx) {
        match cmd {
            ImapCommand::SetLabels { uids: u, add, .. } => {
                assert!(add.contains(&"c/feed".to_string()));
                uids += u.len();
            }
            other => panic!("unexpected {other:?}"),
        }
    }
    assert_eq!(uids, 230);
    let rules = stack_rules(&c);
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].conditions.conditions[0].value, "github:o/r");
}

#[tokio::test]
async fn second_move_updates_the_one_rule_and_reports_previous() {
    let c = ctx();
    add(&c.state, 1, "github:o/r", Container::Feed);
    post(&c.app, "/groups/move", &format!("key={KEY}&to=feed")).await;
    let (_, v) = post(&c.app, "/groups/move", &format!("key={KEY}&to=paper-trail")).await;
    assert_eq!(v["rule"]["created"], false);
    assert_eq!(v["rule"]["previous"], "feed");
    let rules = stack_rules(&c);
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].name, "Stack: o/r → Records");
    // Undo data restores the rule target.
    let id = v["rule"]["id"].as_i64().unwrap();
    let (st, v) = post(&c.app, "/groups/rule", &format!("key={KEY}&to=feed")).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["id"], id);
    assert_eq!(v["previous"], "paper-trail");
    assert_eq!(stack_rules(&c)[0].name, "Stack: o/r → Feed");
}

#[tokio::test]
async fn move_to_done_waiting_or_screener_creates_no_rule() {
    let c = ctx();
    add(&c.state, 1, "github:o/r", Container::Feed);
    let mut from = "feed";
    for to in ["done", "waiting", "screener"] {
        let body = format!("key={KEY}&to={to}&from={from}");
        let (st, v) = post(&c.app, "/groups/move", &body).await;
        from = to;
        assert_eq!(st, StatusCode::OK, "{v}");
        assert!(v["rule"].is_null());
        assert_eq!(container(&c, 1), to);
    }
    assert!(stack_rules(&c).is_empty());
    let (st, _) = post(&c.app, "/groups/move", &format!("key={KEY}&to=nope")).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, _) = post(&c.app, "/groups/move", "key=github%3Ax%2Fy&to=feed").await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn from_scope_limits_the_move() {
    let c = ctx();
    add(&c.state, 1, "github:o/r", Container::Feed);
    add(&c.state, 2, "github:o/r", Container::NeedsAnswer);
    let (_, v) = post(
        &c.app,
        "/groups/move",
        &format!("key={KEY}&to=paper-trail&from=feed"),
    )
    .await;
    assert_eq!(v["threads"], 1);
    assert_eq!(container(&c, 1), "paper-trail");
    assert_eq!(container(&c, 2), "needs-answer");
}

#[tokio::test]
async fn stack_rule_routes_new_mail_and_beats_a_sender_rule() {
    let c = ctx();
    add(&c.state, 1, "github:o/r", Container::NeedsAnswer);
    post(&c.app, "/groups/move", &format!("key={KEY}&to=feed")).await;
    let fetched = |n: u64, thr: u64| {
        FetchedMessage {
        uid: n as u32,
        gm_msgid: n,
        gm_thrid: thr,
        labels: vec!["\\Inbox".into()],
        flags: vec![],
        internal_date: Some(1000 + n as i64),
        modseq: None,
        raw: Some(
            format!(
                "From: notifications@github.com\r\nTo: me@gmail.com\r\nSubject: [o/r] Fix (#{n})\r\n\
                 Message-ID: <{n}@t>\r\n\r\nbody\r\n"
            )
            .into_bytes(),
        ),
        size: None,
    }
    };
    let cfg = c.state.cfg.clone();
    c.state
        .db
        .with_conn(|conn| {
            // A sender rule for the same sender says needs-answer; the stack rule wins.
            email_server::db::rules::upsert_rule(
                conn,
                "notifications@github.com",
                email_server::db::rules::RuleAction::Allow,
                Container::NeedsAnswer,
            )?;
            let out = sync::ingest(conn, &cfg, &fetched(50, 500), false)?;
            assert_eq!(out.container, Container::Feed);
            assert_eq!(threads::get_thread(conn, 500)?.unwrap().container, "feed");
            Ok(())
        })
        .unwrap();
}

#[tokio::test]
async fn trash_whole_stack_makes_no_rule_and_keeps_existing_ones() {
    let c = ctx();
    for n in 1..=3 {
        add(&c.state, n, "github:o/r", Container::Feed);
    }
    add(&c.state, 9, "github:o/other", Container::Feed);
    post(&c.app, "/groups/move", &format!("key={KEY}&to=feed")).await;
    let before = stack_rules(&c);
    let (st, v) = post(&c.app, "/groups/trash", &format!("key={KEY}")).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["threads"], 3);
    let ids: Vec<i64> = v["ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_i64().unwrap())
        .collect();
    assert_eq!(ids.len(), 3);
    for id in &ids {
        let t = c.state.db.with_conn(|x| Ok(trashed_at(x, *id)?)).unwrap();
        assert!(t.is_some());
    }
    assert!(
        c.state
            .db
            .with_conn(|x| Ok(trashed_at(x, 9)?))
            .unwrap()
            .is_none()
    );
    assert_eq!(stack_rules(&c), before);
    // Undo each id.
    let (st, _) = post(&c.app, &format!("/threads/{}/untrash", ids[0]), "").await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = post(&c.app, "/groups/trash", "key=github%3Anone").await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    // Deleting an already deleted stack again is idempotent, not a 404.
    post(&c.app, "/groups/trash", &format!("key={KEY}")).await;
    let (st, v) = post(&c.app, "/groups/trash", &format!("key={KEY}")).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["threads"], 0);
}
