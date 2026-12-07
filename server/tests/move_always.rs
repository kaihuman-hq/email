//! `POST /threads/{id}/container` with `always=1`: move plus a sender rule, so later mail
//! from that sender lands in the same container.

mod common;
use common::{cookie, router};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::rules::{self, RuleAction};
use email_server::db::threads::{self, NewMessage, upsert_message};
use email_server::db::{Container, Db};
use email_server::imap::ImapCommand;
use email_server::imap::client::FetchedMessage;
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

fn rule(state: &AppState, pattern: &str) -> Option<rules::SenderRule> {
    state.db.with_conn(|c| rules::get_rule(c, pattern)).unwrap()
}

#[tokio::test]
async fn always_saves_sender_rule_and_routes_new_mail() {
    let c = ctx();
    // Latest message is my own reply: the rule goes to the other side.
    add(&c.state, 1, 10, "News@Letter.com", Container::Screener);
    add(&c.state, 2, 10, "me@a.com", Container::Screener);

    let (st, body) = post(
        &c.app,
        "/threads/10/container",
        "container=feed&always=1",
        false,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert!(
        body.contains("Moved to Feed · always for news@letter.com"),
        "{body}"
    );
    let r = rule(&c.state, "news@letter.com").expect("rule saved");
    assert_eq!(
        (r.action, r.target_container),
        (RuleAction::Allow, Container::Feed)
    );
    let t = c
        .state
        .db
        .with_conn(|x| threads::get_thread(x, 10))
        .unwrap()
        .unwrap();
    assert_eq!(t.container, "feed");

    // JSON tells the client whether this action created the rule (undo deletes only then).
    let (st, body) = post(
        &c.app,
        "/threads/10/container",
        "container=paper-trail&always=1",
        true,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["container"], "paper-trail");
    assert_eq!(v["previous"], "feed");
    assert_eq!(v["rule"]["pattern"], "news@letter.com");
    assert_eq!(v["rule"]["created"], false);
    assert_eq!(
        rule(&c.state, "news@letter.com").unwrap().target_container,
        Container::PaperTrail
    );

    // A new thread from that sender is routed by the rule at ingest.
    let raw = "From: news@letter.com\r\nTo: me@a.com\r\nSubject: Issue 2\r\nMessage-ID: <n2@x>\r\n\r\nbody\r\n";
    let f = FetchedMessage {
        uid: 50,
        gm_msgid: 50,
        gm_thrid: 500,
        labels: vec!["\\Inbox".into()],
        raw: Some(raw.as_bytes().to_vec()),
        ..Default::default()
    };
    let cfg = Arc::clone(&c.state.cfg);
    let out = c
        .state
        .db
        .with_conn(|x| email_server::imap::sync::ingest(x, &cfg, &f, false))
        .unwrap();
    assert_eq!(out.container, Container::PaperTrail);
}

#[tokio::test]
async fn always_json_reports_created_rule() {
    let c = ctx();
    add(&c.state, 1, 10, "a@b.c", Container::Screener);
    let (st, body) = post(
        &c.app,
        "/threads/10/container",
        "container=needs-answer&always=1",
        true,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["rule"]["pattern"], "a@b.c");
    assert_eq!(v["rule"]["created"], true);
    assert_eq!(v["previous"], "screener");
    // `always=0` opts out: no rule change in the answer.
    let (_, body) = post(
        &c.app,
        "/threads/10/container",
        "container=feed&always=0",
        true,
    )
    .await;
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert!(v["rule"].is_null(), "{body}");
    assert_eq!(
        rule(&c.state, "a@b.c").unwrap().target_container,
        Container::NeedsAnswer
    );
}

#[tokio::test]
async fn plain_move_saves_sender_rule_implicitly() {
    let c = ctx();
    add(&c.state, 1, 10, "a@b.c", Container::NeedsAnswer);
    c.state
        .db
        .with_conn(|x| rules::upsert_rule(x, "a@b.c", RuleAction::Allow, Container::NeedsAnswer))
        .unwrap();
    let (st, body) = post(&c.app, "/threads/10/container", "container=feed", true).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["rule"]["kind"], "sender");
    assert_eq!(v["rule"]["pattern"], "a@b.c");
    assert_eq!(v["rule"]["previous"], "needs-answer");
    assert_eq!(
        rule(&c.state, "a@b.c").unwrap().target_container,
        Container::Feed
    );
    let (_, body) = post(
        &c.app,
        "/threads/10/container",
        "container=paper-trail",
        false,
    )
    .await;
    assert!(body.contains("new mail from a@b.c goes there"), "{body}");

    // Done creates no rule.
    add(&c.state, 2, 20, "d@e.f", Container::NeedsAnswer);
    let (st, body) = post(&c.app, "/threads/20/container", "container=done", true).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert!(rule(&c.state, "d@e.f").is_none());
    assert!(serde_json::from_str::<serde_json::Value>(&body).unwrap()["rule"].is_null());
}

#[tokio::test]
async fn plain_move_of_a_stack_thread_saves_a_stack_rule() {
    use email_server::db::{smart_rules, workflow};
    use email_server::workflow::Group;
    let c = ctx();
    add(&c.state, 1, 10, "support@npmjs.com", Container::Screener);
    c.state
        .db
        .with_conn(|x| {
            workflow::set_group(
                x,
                10,
                Some(&Group {
                    kind: "npm".into(),
                    key: "npm:left-pad".into(),
                    title: "left-pad".into(),
                }),
            )
        })
        .unwrap();
    let (st, body) = post(&c.app, "/threads/10/container", "container=feed", true).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["rule"]["kind"], "stack");
    assert_eq!(v["rule"]["key"], "npm:left-pad");
    assert_eq!(v["rule"]["created"], true);
    assert!(v["rule"]["id"].is_number(), "{body}");
    assert!(rule(&c.state, "support@npmjs.com").is_none());
    let found = c
        .state
        .db
        .with_conn(|x| smart_rules::find_stack_rule(x, "npm:left-pad"))
        .unwrap();
    assert!(found.is_some());
    let (_, body) = post(
        &c.app,
        "/threads/10/container",
        "container=paper-trail",
        false,
    )
    .await;
    assert!(body.contains("new mail in left-pad goes there"), "{body}");
}

#[tokio::test]
async fn plain_move_never_fails_for_own_or_blocked_senders() {
    let c = ctx();
    add(&c.state, 1, 10, "me@a.com", Container::NeedsAnswer);
    add(&c.state, 2, 20, "bad@spam.biz", Container::Screener);
    c.state
        .db
        .with_conn(|x| rules::upsert_rule(x, "bad@spam.biz", RuleAction::Block, Container::Done))
        .unwrap();
    let (st, body) = post(&c.app, "/threads/10/container", "container=feed", true).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert!(serde_json::from_str::<serde_json::Value>(&body).unwrap()["rule"].is_null());
    let (st, body) = post(&c.app, "/threads/20/container", "container=feed", true).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert!(v["rule"].is_null());
    assert_eq!(v["blocked"], "bad@spam.biz");
    assert_eq!(
        rule(&c.state, "bad@spam.biz").unwrap().action,
        RuleAction::Block
    );
}

#[tokio::test]
async fn always_never_overwrites_a_block_rule() {
    let c = ctx();
    add(&c.state, 1, 10, "Bad@Spam.biz", Container::Screener);
    c.state
        .db
        .with_conn(|x| rules::upsert_rule(x, "bad@spam.biz", RuleAction::Block, Container::Done))
        .unwrap();
    let (st, body) = post(
        &c.app,
        "/threads/10/container",
        "container=feed&always=1",
        true,
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT, "{body}");
    assert!(body.contains("bad@spam.biz is blocked"), "{body}");
    assert_eq!(
        rule(&c.state, "bad@spam.biz").unwrap().action,
        RuleAction::Block
    );
    let t = c
        .state
        .db
        .with_conn(|x| threads::get_thread(x, 10))
        .unwrap()
        .unwrap();
    assert_eq!(t.container, "screener", "refused request moved the thread");
    // The restore endpoint refuses too.
    let (st, _) = post(
        &c.app,
        "/rules",
        "pattern=bad@spam.biz&container=feed",
        false,
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
}

#[tokio::test]
async fn replacing_an_allow_rule_reports_it_and_restore_puts_it_back() {
    let c = ctx();
    add(&c.state, 1, 10, "a@b.c", Container::Screener);
    c.state
        .db
        .with_conn(|x| rules::upsert_rule(x, "a@b.c", RuleAction::Allow, Container::PaperTrail))
        .unwrap();
    let (st, body) = post(
        &c.app,
        "/threads/10/container",
        "container=feed&always=1",
        true,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["rule"]["created"], false);
    assert_eq!(v["rule"]["previous"], "paper-trail");
    assert_eq!(
        rule(&c.state, "a@b.c").unwrap().target_container,
        Container::Feed
    );
    // Undo: restore the previous rule.
    let (st, body) = post(
        &c.app,
        "/rules",
        "pattern=a@b.c&container=paper-trail",
        false,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(
        rule(&c.state, "a@b.c").unwrap().target_container,
        Container::PaperTrail
    );
    let (st, _) = post(&c.app, "/rules", "pattern=a@b.c&container=done", false).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn always_refused_for_own_mail_and_non_sorting_targets() {
    let c = ctx();
    add(&c.state, 1, 10, "me@a.com", Container::NeedsAnswer);
    add(&c.state, 2, 20, "Me@Gmail.com", Container::NeedsAnswer);
    add(&c.state, 3, 30, "x@y.z", Container::NeedsAnswer);
    for id in [10, 20] {
        let (st, body) = post(
            &c.app,
            &format!("/threads/{id}/container"),
            "container=feed&always=1",
            false,
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{body}");
    }
    for target in ["done", "screener", "waiting"] {
        let (st, _) = post(
            &c.app,
            "/threads/30/container",
            &format!("container={target}&always=1"),
            false,
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{target}");
    }
    let n = c
        .state
        .db
        .with_conn(|x| rules::list_rules(x))
        .unwrap()
        .len();
    assert_eq!(n, 0);
    // Nothing moved by a refused request.
    let t = c
        .state
        .db
        .with_conn(|x| threads::get_thread(x, 30))
        .unwrap()
        .unwrap();
    assert_eq!(t.container, "needs-answer");
    // A plain move of my own thread still works.
    let (st, _) = post(&c.app, "/threads/10/container", "container=feed", false).await;
    assert_eq!(st, StatusCode::OK);
}
