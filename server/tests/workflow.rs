//! Workflow route tests (docs/workflow-api.md): in-memory DB, fake IMAP worker.

mod common;
use common::{cookie, router};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::workflow::{self as wf, SpamRow};
use email_server::db::{Container, Db};
use email_server::imap::{ImapCommand, SpamAction};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use email_server::workflow::Group;
use http_body_util::BodyExt;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

const CFG: &str = r#"
[server]
auth_token_env = "PATH"
[gmail]
username = "me@gmail.com"
"#;

struct Ctx {
    app: Router,
    state: AppState,
    imap_rx: mpsc::Receiver<ImapCommand>,
}

fn ctx() -> Ctx {
    ctx_with("")
}

fn ctx_with(extra: &str) -> Ctx {
    let cfg = Arc::new(Config::from_toml_str(&format!("{CFG}{extra}")).unwrap());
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
                subject: format!("subject {msgid}"),
                body_text: "hello".into(),
                labels: labels.iter().map(|s| s.to_string()).collect(),
                received_at: 1_700_000_000 + msgid,
                ..Default::default()
            };
            upsert_message(conn, &m, c)?;
            Ok(())
        })
        .unwrap();
}

fn set_group(state: &AppState, thrid: i64, key: &str) {
    let g = Group {
        kind: "github".into(),
        key: key.into(),
        title: key.trim_start_matches("github:").into(),
    };
    state
        .db
        .with_conn(|c| wf::set_group(c, thrid, Some(&g)).map(|_| ()))
        .unwrap();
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

fn form(method: &str, uri: &str, body: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn enc(s: &str) -> String {
    email_server::web::templates::url_escape(s)
}

fn json(body: &str) -> serde_json::Value {
    serde_json::from_str(body).unwrap_or_else(|e| panic!("{e}: {body}"))
}

#[tokio::test]
async fn stacks_list_threads_and_bulk_archive() {
    let mut c = ctx();
    add(
        &c.state,
        1,
        10,
        "n@github.com",
        Container::Feed,
        &["\\Inbox"],
    );
    add(
        &c.state,
        2,
        20,
        "n@github.com",
        Container::Feed,
        &["\\Inbox"],
    );
    add(&c.state, 3, 30, "friend@x.com", Container::NeedsAnswer, &[]);
    set_group(&c.state, 10, "github:o/r");
    set_group(&c.state, 20, "github:o/r");

    let (st, body) = send(&c.app, get("/groups"), true).await;
    assert_eq!(st, StatusCode::OK);
    let v = json(&body);
    assert_eq!(v[0]["key"], "github:o/r");
    assert_eq!(v[0]["threads"], 2);
    let (st, html) = send(&c.app, get("/groups?container=feed"), false).await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        html.contains("o/r") && html.contains("key=github%3Ao%2Fr"),
        "{html}"
    );
    assert_eq!(
        send(&c.app, get("/groups?container=nope"), false).await.0,
        StatusCode::BAD_REQUEST
    );

    let uri = format!("/groups/threads?key={}", enc("github:o/r"));
    let v = json(&send(&c.app, get(&uri), true).await.1);
    assert_eq!(v.as_array().unwrap().len(), 2);
    assert_eq!(v[0]["gm_thrid"], 20);
    assert_eq!(v[0]["group"]["kind"], "github");

    let body = format!("key={}&action=archive", enc("github:o/r"));
    let (st, body) = send(&c.app, form("POST", "/groups/action", &body), true).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(json(&body)["threads"], 2);
    match common::take_mutation(&c.state, &mut c.imap_rx).unwrap() {
        ImapCommand::SetLabels {
            uids,
            add,
            remove,
            gm_thrid,
        } => {
            assert_eq!((gm_thrid, uids), (None, vec![1, 2]));
            assert!(add.is_empty());
            assert!(
                remove.contains(&"\\Inbox".to_string()) && remove.contains(&"c/feed".to_string())
            );
        }
        other => panic!("unexpected {other:?}"),
    }
    assert!(common::take_mutation(&c.state, &mut c.imap_rx).is_none());
    let t = c
        .state
        .db
        .with_conn(|x| wf::thread_info(x, 10))
        .unwrap()
        .unwrap();
    assert_eq!(t.thread.container, "done");

    // Mark read / label a stack (done threads included with container=done).
    let body = format!("key={}&action=read&container=done", enc("github:o/r"));
    send(&c.app, form("POST", "/groups/action", &body), false).await;
    assert!(
        matches!(common::take_mutation(&c.state, &mut c.imap_rx).unwrap(), ImapCommand::SetFlags { uids, .. } if uids == vec![1, 2])
    );
    let body = format!(
        "key={}&action=label&label=OSS&container=done",
        enc("github:o/r")
    );
    send(&c.app, form("POST", "/groups/action", &body), false).await;
    assert!(
        matches!(common::take_mutation(&c.state, &mut c.imap_rx).unwrap(), ImapCommand::SetLabels { add, .. } if add == vec!["OSS"])
    );
    let bad = format!("key={}&action=label&label=c%2Ffeed", enc("github:o/r"));
    assert_eq!(
        send(&c.app, form("POST", "/groups/action", &bad), false)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    let bad = format!("key={}&action=explode", enc("github:o/r"));
    assert_eq!(
        send(&c.app, form("POST", "/groups/action", &bad), false)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );

    let (st, body) = send(&c.app, form("POST", "/groups/recompute", ""), true).await;
    assert_eq!(st, StatusCode::OK);
    // Fixture subjects carry no repo: groups are cleared.
    assert_eq!(json(&body)["changed"], 2);
}

#[tokio::test]
async fn needs_action_toggle() {
    let c = ctx();
    add(&c.state, 1, 10, "n@github.com", Container::Feed, &[]);
    let (st, html) = send(
        &c.app,
        form("POST", "/threads/10/needs-action", "value=true"),
        false,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(html.contains("data-needs-action=\"true\""), "{html}");
    let v = json(&send(&c.app, get("/needs-action"), true).await.1);
    assert_eq!(v[0]["gm_thrid"], 10);
    assert_eq!(v[0]["needs_action"], true);
    send(
        &c.app,
        form("POST", "/threads/10/needs-action", "value=false"),
        false,
    )
    .await;
    assert!(
        json(&send(&c.app, get("/needs-action"), true).await.1)
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        send(
            &c.app,
            form("POST", "/threads/99/needs-action", "value=true"),
            false
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        send(
            &c.app,
            form("POST", "/threads/10/needs-action", "value=maybe"),
            false
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn thread_labels_add_remove_and_list() {
    let mut c = ctx();
    add(
        &c.state,
        1,
        10,
        "a@x.com",
        Container::Feed,
        &["\\Inbox", "c/feed", "Work"],
    );
    c.state
        .db
        .with_conn(|x| wf::replace_gmail_labels(x, &["Work".into(), "Later".into()]))
        .unwrap();

    let v = json(&send(&c.app, get("/labels"), true).await.1);
    assert_eq!(v[0]["name"], "Later");
    assert_eq!(
        (v[1]["name"].as_str(), v[1]["threads"].as_i64()),
        (Some("Work"), Some(1))
    );

    let (st, body) = send(
        &c.app,
        form("POST", "/threads/10/labels", "label=Gesch%C3%A4ft"),
        true,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let v = json(&body);
    assert_eq!(v["labels"], serde_json::json!(["Gesch\u{e4}ft", "Work"]));
    match common::take_mutation(&c.state, &mut c.imap_rx).unwrap() {
        ImapCommand::SetLabels {
            gm_thrid,
            uids,
            add,
            remove,
        } => {
            assert_eq!((gm_thrid, uids), (Some(10), vec![1]));
            assert_eq!((add, remove.len()), (vec!["Gesch\u{e4}ft".to_string()], 0));
        }
        other => panic!("unexpected {other:?}"),
    }
    send(
        &c.app,
        form("POST", "/threads/10/labels", "label=Work&op=remove"),
        false,
    )
    .await;
    assert!(
        matches!(common::take_mutation(&c.state, &mut c.imap_rx).unwrap(), ImapCommand::SetLabels { remove, .. } if remove == vec!["Work"])
    );
    let v = json(&send(&c.app, get("/threads/10/labels"), true).await.1);
    assert_eq!(v["labels"], serde_json::json!(["Gesch\u{e4}ft"]));
    let v = json(
        &send(
            &c.app,
            get(&format!("/labels/threads?label={}", enc("Gesch\u{e4}ft"))),
            true,
        )
        .await
        .1,
    );
    assert_eq!(v[0]["gm_thrid"], 10);
    let (_, html) = send(&c.app, get("/threads/10/labels"), false).await;
    assert!(
        html.contains("wf-thread-labels") && html.contains("Later"),
        "{html}"
    );

    assert_eq!(
        send(
            &c.app,
            form("POST", "/threads/10/labels", "label=%5CStarred"),
            false
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        send(&c.app, form("POST", "/threads/99/labels", "label=X"), false)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        send(&c.app, get("/threads/99/labels"), false).await.0,
        StatusCode::NOT_FOUND
    );
}

/// Answer ack-carrying IMAP commands like the sync worker would.
fn fake_imap(state: AppState, mut rx: mpsc::Receiver<ImapCommand>) {
    tokio::spawn(async move {
        while let Some(cmd) = rx.recv().await {
            match cmd {
                ImapCommand::ListLabels { ack } => {
                    let labels = vec!["Fresh".to_string()];
                    let l = labels.clone();
                    state
                        .db
                        .call(move |c| wf::replace_gmail_labels(c, &l))
                        .await
                        .unwrap();
                    let _ = ack.send(Ok(labels));
                }
                ImapCommand::FetchSpam { limit, ack } => {
                    assert_eq!(limit, 100);
                    let row = SpamRow {
                        gm_msgid: 77,
                        gm_thrid: 77,
                        uid: 5,
                        uid_validity: 1,
                        from_addr: "s@spam.biz".into(),
                        from_name: "Spammer".into(),
                        subject: "You won".into(),
                        snippet: "claim".into(),
                        received_at: 1_700_000_000,
                    };
                    state
                        .db
                        .call(move |c| wf::replace_spam(c, &[row]))
                        .await
                        .unwrap();
                    let _ = ack.send(Ok(1));
                }
                ImapCommand::Spam {
                    gm_msgid,
                    action,
                    ack,
                } => {
                    assert!(matches!(action, SpamAction::NotSpam | SpamAction::Delete));
                    state
                        .db
                        .call(move |c| wf::delete_spam(c, gm_msgid))
                        .await
                        .unwrap();
                    let _ = ack.send(Ok(()));
                }
                _ => {}
            }
        }
    });
}

#[tokio::test]
async fn spam_view_and_actions() {
    let c = ctx();
    fake_imap(c.state.clone(), c.imap_rx);
    assert!(
        json(&send(&c.app, get("/spam"), true).await.1)
            .as_array()
            .unwrap()
            .is_empty()
    );
    let (st, html) = send(&c.app, form("POST", "/spam/refresh", ""), false).await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        html.contains("You won") && html.contains("/spam/77/not-spam"),
        "{html}"
    );
    // Spam never appears as a thread / in containers.
    assert!(
        c.state
            .db
            .with_conn(|x| email_server::db::threads::get_thread(x, 77))
            .unwrap()
            .is_none()
    );
    let (st, body) = send(&c.app, form("POST", "/spam/77/not-spam", ""), true).await;
    assert_eq!(st, StatusCode::OK);
    assert!(json(&body).as_array().unwrap().is_empty());
    assert_eq!(
        send(&c.app, form("POST", "/spam/77/delete", ""), false)
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    let v = json(
        &send(&c.app, form("POST", "/labels/refresh", ""), true)
            .await
            .1,
    );
    assert_eq!(v[0]["name"], "Fresh");
}

#[tokio::test]
async fn imap_errors_surface() {
    let c = ctx();
    drop(c.imap_rx);
    assert_eq!(
        send(&c.app, form("POST", "/spam/refresh", ""), false)
            .await
            .0,
        StatusCode::SERVICE_UNAVAILABLE
    );
}

#[tokio::test]
async fn smart_rules_crud_dry_run_and_apply() {
    let mut c = ctx();
    add(&c.state, 1, 10, "a@news.com", Container::Feed, &["\\Inbox"]);
    add(
        &c.state,
        2,
        20,
        "b@news.com",
        Container::Screener,
        &["\\Inbox"],
    );
    add(
        &c.state,
        3,
        30,
        "x@other.com",
        Container::Feed,
        &["\\Inbox"],
    );
    let cond = enc(r#"{"conditions":[{"field":"from","value":"@news.com"}]}"#);
    let acts = enc(r#"[{"type":"add_label","label":"News"},{"type":"archive"}]"#);

    let (st, body) = send(
        &c.app,
        form(
            "POST",
            "/smart-rules/dry-run",
            &format!("conditions={cond}"),
        ),
        true,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let v = json(&body);
    assert_eq!(
        (v["matched"].as_i64(), v["dry_run"].as_bool()),
        (Some(2), Some(true))
    );
    assert_eq!(v["sample"][0]["gm_thrid"], 20);

    let (st, body) = send(
        &c.app,
        form(
            "POST",
            "/smart-rules",
            &format!("name=News&conditions={cond}&actions={acts}"),
        ),
        true,
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{body}");
    let rule = json(&body);
    let id = rule["id"].as_i64().unwrap();
    assert_eq!(rule["enabled"], true);
    assert_eq!(rule["actions"][1]["type"], "archive");
    let second = send(
        &c.app,
        form(
            "POST",
            "/smart-rules",
            &format!("name=Two&enabled=false&conditions={cond}&actions={acts}"),
        ),
        true,
    )
    .await;
    let id2 = json(&second.1)["id"].as_i64().unwrap();

    let (st, html) = send(&c.app, get("/smart-rules"), false).await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        html.contains("News") && html.contains("data-enabled=\"false\""),
        "{html}"
    );
    assert!(
        html.contains("rule-if") && html.contains("rule-then") && html.contains("data-rule="),
        "{html}"
    );
    assert!(
        html.contains("chip-info\">Off") && html.contains("data-rule-edit"),
        "{html}"
    );
    let v = json(
        &send(
            &c.app,
            form(
                "POST",
                &format!("/smart-rules/{id2}/position"),
                "position=1",
            ),
            true,
        )
        .await
        .1,
    );
    assert_eq!(v[0]["id"].as_i64(), Some(id2));
    let v = json(
        &send(
            &c.app,
            form("POST", &format!("/smart-rules/{id2}/enabled"), "value=true"),
            true,
        )
        .await
        .1,
    );
    assert_eq!(v["enabled"], true);
    let upd = format!("name=Renamed&conditions={cond}&actions={acts}");
    let v = json(
        &send(
            &c.app,
            form("PUT", &format!("/smart-rules/{id}"), &upd),
            true,
        )
        .await
        .1,
    );
    assert_eq!(v["name"], "Renamed");
    assert_eq!(
        json(
            &send(&c.app, get(&format!("/smart-rules/{id}")), true)
                .await
                .1
        )["name"],
        "Renamed"
    );

    // Dry run of a saved rule changes nothing.
    let v = json(
        &send(
            &c.app,
            form("POST", &format!("/smart-rules/{id}/apply"), "dry_run=1"),
            true,
        )
        .await
        .1,
    );
    assert_eq!(
        (v["matched"].as_i64(), v["changed"].as_i64()),
        (Some(2), Some(0))
    );
    assert!(common::take_mutation(&c.state, &mut c.imap_rx).is_none());
    // Apply: both threads labeled + archived, merged into one STORE per change.
    let (st, body) = send(
        &c.app,
        form("POST", &format!("/smart-rules/{id}/apply"), ""),
        true,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(json(&body)["changed"], 2);
    let mut cmds = Vec::new();
    while let Some(cmd) = common::take_mutation(&c.state, &mut c.imap_rx) {
        cmds.push(cmd);
    }
    assert_eq!(cmds.len(), 2, "{cmds:?}"); // label + archive, each merged over both threads
    assert!(
        matches!(&cmds[0], ImapCommand::SetLabels { add, uids, .. } if add == &vec!["News"] && uids == &vec![1, 2])
    );
    let t = c
        .state
        .db
        .with_conn(|x| wf::thread_info(x, 20))
        .unwrap()
        .unwrap();
    assert_eq!(
        (t.thread.container.as_str(), t.labels),
        ("done", vec!["News".to_string()])
    );

    // Validation.
    let bad = format!(
        "name=X&conditions={}&actions={acts}",
        enc(r#"{"conditions":[]}"#)
    );
    assert_eq!(
        send(&c.app, form("POST", "/smart-rules", &bad), false)
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let bad = format!("name=X&conditions=nope&actions={acts}");
    assert_eq!(
        send(&c.app, form("POST", "/smart-rules", &bad), false)
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        send(&c.app, get("/smart-rules/999"), false).await.0,
        StatusCode::NOT_FOUND
    );

    let v = json(
        &send(
            &c.app,
            Request::delete(format!("/smart-rules/{id}"))
                .body(Body::empty())
                .unwrap(),
            true,
        )
        .await
        .1,
    );
    assert_eq!(v.as_array().unwrap().len(), 1);
    let del = Request::delete(format!("/smart-rules/{id}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&c.app, del, false).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn workflow_routes_require_auth() {
    let c = ctx();
    for uri in [
        "/groups",
        "/needs-action",
        "/labels",
        "/spam",
        "/smart-rules",
    ] {
        let res = c.app.clone().oneshot(get(uri)).await.unwrap();
        assert_ne!(res.status(), StatusCode::OK, "{uri}");
    }
}

#[tokio::test]
async fn dev_view_orders_stacks_and_moves_threads() {
    let mut c = ctx();
    // 10 + 20: stack github:o/a (10 needs you, older); 60: newest single stack;
    // 30: manual-less personal; 40: dev in done; 50: personal moved by hand later.
    add(&c.state, 1, 10, "n@github.com", Container::Feed, &[]);
    add(&c.state, 2, 20, "n@github.com", Container::Feed, &[]);
    add(
        &c.state,
        3,
        30,
        "friend@home.org",
        Container::NeedsAnswer,
        &[],
    );
    add(&c.state, 4, 40, "n@github.com", Container::Done, &[]);
    add(
        &c.state,
        5,
        50,
        "friend@home.org",
        Container::NeedsAnswer,
        &[],
    );
    add(&c.state, 6, 60, "n@github.com", Container::Feed, &[]);
    set_group(&c.state, 10, "github:o/a");
    set_group(&c.state, 20, "github:o/a");
    set_group(&c.state, 40, "github:o/a");
    set_group(&c.state, 60, "github:o/c");
    c.state
        .db
        .with_conn(|x| {
            for id in [10, 20, 40, 60] {
                wf::set_dev_auto(x, id, true)?;
            }
            wf::set_needs_action(x, 10, true)?;
            Ok(())
        })
        .unwrap();

    let v = json(&send(&c.app, get("/dev"), true).await.1);
    let ids: Vec<i64> = v["threads"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["gm_thrid"].as_i64().unwrap())
        .collect();
    assert_eq!(
        ids,
        vec![10, 60, 20],
        "needs you first, then newest; done excluded"
    );
    let keys: Vec<&str> = v["stacks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["key"].as_str().unwrap())
        .collect();
    assert_eq!(keys, vec!["github:o/a", "github:o/c"]);
    assert_eq!(v["stacks"][0]["needs_action"], 1);

    let (st, html) = send(&c.app, get("/dev"), false).await;
    assert_eq!(st, StatusCode::OK);
    let pos = |needle: &str| {
        html.find(needle)
            .unwrap_or_else(|| panic!("{needle} in {html}"))
    };
    assert!(
        pos("data-stack=\"github:o/a\"") < pos("id=\"t-60\""),
        "{html}"
    );
    assert!(!html.contains("id=\"t-40\"") && !html.contains("id=\"t-30\""));

    // Move to Dev: persisted, labelled in Gmail once.
    let (st, body) = send(&c.app, form("POST", "/threads/30/dev", ""), true).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(json(&body)["changed"], serde_json::json!([30]));
    assert!(matches!(
        common::take_mutation(&c.state, &mut c.imap_rx).unwrap(),
        ImapCommand::SetLabels { gm_thrid: Some(30), add, .. } if add == vec!["Dev".to_string()]
    ));
    send(&c.app, form("POST", "/threads/30/dev", ""), true).await;
    assert!(
        common::take_mutation(&c.state, &mut c.imap_rx).is_none(),
        "already labelled: no second STORE"
    );
    let v = json(&send(&c.app, get("/dev"), true).await.1);
    assert_eq!(v["threads"].as_array().unwrap().len(), 4);
    let (_, side) = send(&c.app, get("/sidebar"), false).await;
    assert!(side.contains("href=\"#dev\""), "{side}");
    assert_eq!(
        send(&c.app, form("POST", "/threads/99/dev", ""), true)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn dev_view_hidden_when_disabled() {
    let c = ctx_with("[dev]\nenabled = false\n");
    add(&c.state, 1, 10, "n@github.com", Container::Feed, &[]);
    assert_eq!(
        send(&c.app, get("/dev"), true).await.0,
        StatusCode::NOT_FOUND
    );
    let (_, side) = send(&c.app, get("/sidebar"), false).await;
    assert!(!side.contains("#dev"), "{side}");
}

#[tokio::test]
async fn new_sender_in_known_thread_is_flagged() {
    let c = ctx();
    add(&c.state, 1, 900, "ann@x.com", Container::NeedsAnswer, &[]);
    add(&c.state, 2, 900, "ann@x.com", Container::NeedsAnswer, &[]);
    add(
        &c.state,
        3,
        900,
        "eve@evil.example",
        Container::NeedsAnswer,
        &[],
    );
    let (st, body) = send(
        &c.app,
        Request::get("/threads/900")
            .header("hx-request", "true")
            .body(Body::empty())
            .unwrap(),
        false,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        body.matches("New sender in this conversation").count(),
        1,
        "{body}"
    );
    assert!(body.contains("eve@evil.example"));
}
