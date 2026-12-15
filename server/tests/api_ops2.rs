//! Mobile API v2 ops on `POST /api/v1/actions` (plan `docs/plans/mobile2-plan.md`, section 3,
//! "Ops (S3)"): mute, needs, remind, label, project, delete_after, spam, not_spam,
//! stack_move. Per op: the effect, the Gmail rows in `imap_queue`, and `undo` posted back
//! restores the exact state.

mod common;
use common::router;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db, now_unix, smart_rules, workflow as wf};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use email_server::workflow::Group;
use email_server::workflow::delete_after as da;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

struct Ctx {
    app: Router,
    state: AppState,
    _rx: mpsc::Receiver<email_server::imap::ImapCommand>,
}

fn ctx() -> Ctx {
    let toml = "[server]\nauth_token_env = \"PATH\"\n[gmail]\nusername = \"me@gmail.com\"\n";
    let cfg = Arc::new(Config::from_toml_str(toml).unwrap());
    let (ui_tx, _) = broadcast::channel(64);
    let (imap_tx, rx) = mpsc::channel(256);
    let state = AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    };
    let rows: [(i64, Container, &str, &[&str]); 5] = [
        (1, Container::NeedsAnswer, "a@x.com", &["Work", "Old"]),
        (2, Container::NeedsAnswer, "b@x.com", &[]),
        (3, Container::Feed, "c@x.com", &[]),
        (5, Container::Feed, "n@gh.com", &[]),
        (6, Container::Feed, "n@gh.com", &[]),
    ];
    for (id, c, from, extra) in rows {
        let mut labels = vec!["\\Inbox".to_string()];
        labels.extend(extra.iter().map(|l| l.to_string()));
        state
            .db
            .with_conn(move |conn| {
                let m = NewMessage {
                    gm_msgid: id,
                    gm_thrid: id,
                    imap_uid: id as u32,
                    message_id_header: format!("<m{id}@x>"),
                    from_addr: from.into(),
                    subject: format!("s{id}"),
                    body_text: "hello".into(),
                    labels,
                    received_at: 1_700_000_000 + id,
                    ..Default::default()
                };
                upsert_message(conn, &m, c)?;
                Ok(())
            })
            .unwrap();
    }
    state
        .db
        .with_conn(|c| {
            for i in [5, 6] {
                wf::set_group(
                    c,
                    i,
                    Some(&Group {
                        kind: "github".into(),
                        key: "github:a/b".into(),
                        title: "a/b".into(),
                    }),
                )?;
            }
            wf::set_needs_action(c, 2, true)?;
            Ok(())
        })
        .unwrap();
    Ctx {
        app: router(state.clone()),
        state,
        _rx: rx,
    }
}

async fn actions(app: &Router, ops: Value) -> (StatusCode, Value) {
    let r = Request::post("/api/v1/actions")
        .header(header::AUTHORIZATION, common::bearer())
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json!({ "ops": ops }).to_string()))
        .unwrap();
    let res = app.clone().oneshot(r).await.unwrap();
    let st = res.status();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (st, serde_json::from_slice(&b).unwrap_or(Value::Null))
}

fn q<T: Send + 'static>(
    s: &AppState,
    f: impl FnOnce(&rusqlite::Connection) -> rusqlite::Result<T> + Send + 'static,
) -> T {
    s.db.with_conn(move |c| Ok(f(c)?)).unwrap()
}

fn container(s: &AppState, t: i64) -> String {
    q(s, move |c| {
        c.query_row(
            "SELECT container FROM threads WHERE gm_thrid = ?1",
            [t],
            |r| r.get(0),
        )
    })
}

fn num(s: &AppState, sql: &'static str, t: i64) -> i64 {
    q(s, move |c| c.query_row(sql, [t], |r| r.get(0)))
}

fn labels(s: &AppState, t: i64) -> Vec<String> {
    s.db.with_conn(move |c| wf::thread_labels(c, t)).unwrap()
}

fn queued(s: &AppState) -> i64 {
    q(s, |c| {
        c.query_row("SELECT count(*) FROM imap_queue", [], |r| r.get(0))
    })
}

/// Post `op`, expect success; return the undo list and the number of new queue rows.
async fn ok(c: &Ctx, op: Value) -> (Value, i64) {
    let before = queued(&c.state);
    let (st, v) = actions(&c.app, json!([op])).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["results"][0]["ok"], true, "{v}");
    (v["results"][0]["undo"].clone(), queued(&c.state) - before)
}

/// Post every op of an undo list; all must succeed.
async fn undo_all(c: &Ctx, undo: &Value) {
    let (st, v) = actions(&c.app, undo.clone()).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    for r in v["results"].as_array().unwrap() {
        assert_eq!(r["ok"], true, "{v}");
    }
}

/// Post `op`, expect `ok:false` with `code`; nothing is queued.
async fn refused(c: &Ctx, op: Value, code: &str) {
    let before = queued(&c.state);
    let (st, v) = actions(&c.app, json!([op])).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["results"][0]["ok"], false, "{op} {v}");
    assert_eq!(v["results"][0]["error"], code, "{op} {v}");
    assert_eq!(queued(&c.state), before, "{op}");
}

#[tokio::test]
async fn label_adds_removes_and_undo_restores_each_thread() {
    let c = ctx();
    let (l1, l2) = (labels(&c.state, 1), labels(&c.state, 2));
    let (undo, rows) = ok(
        &c,
        json!({"op":"label","ids":["1","2"],"add":["Receipts","Work"],"remove":["Old"]}),
    )
    .await;
    assert!(rows >= 1);
    let n1 = labels(&c.state, 1);
    assert!(n1.contains(&"Receipts".into()) && n1.contains(&"Work".into()));
    assert!(!n1.contains(&"Old".into()));
    let n2 = labels(&c.state, 2);
    assert!(n2.contains(&"Receipts".into()) && n2.contains(&"Work".into()));
    // One op per distinct diff: thread 1 gained Receipts, lost Old; thread 2 gained both.
    let u = undo.as_array().unwrap();
    assert_eq!(u.len(), 2, "{undo}");
    for o in u {
        assert_eq!(o["op"], "label");
    }
    let before = queued(&c.state);
    undo_all(&c, &undo).await;
    assert!(queued(&c.state) > before);
    assert_eq!(labels(&c.state, 1), l1);
    assert_eq!(labels(&c.state, 2), l2);

    // Nothing changes: no undo.
    let (undo, rows) = ok(
        &c,
        json!({"op":"label","ids":["1"],"add":["Work"],"remove":[]}),
    )
    .await;
    assert!(undo.is_null(), "{undo}");
    assert_eq!(rows, 0);
}

#[tokio::test]
async fn label_refuses_app_project_delete_and_size_labels() {
    let c = ctx();
    for l in [
        "To do",
        "Snoozed",
        "Muted",
        "Projects/x",
        "Projects",
        "Delete/2026-01-01",
        "Delete/x",
        "To be deleted",
        "Size/1MB+",
        "c/feed",
        "\\Inbox",
    ] {
        refused(
            &c,
            json!({"op":"label","ids":["1"],"add":[l],"remove":[]}),
            "bad_label",
        )
        .await;
        refused(
            &c,
            json!({"op":"label","ids":["1"],"add":[],"remove":[l]}),
            "bad_label",
        )
        .await;
    }
    assert_eq!(labels(&c.state, 1), vec!["Old".to_string(), "Work".into()]);
}

#[tokio::test]
async fn mute_archives_and_undo_restores_container_needs_and_unread() {
    let c = ctx();
    let (undo, rows) = ok(&c, json!({"op":"mute","ids":["2"],"on":true})).await;
    assert!(rows >= 1);
    assert_eq!(container(&c.state, 2), "done");
    assert_eq!(
        num(&c.state, "SELECT muted FROM threads WHERE gm_thrid = ?1", 2),
        1
    );
    assert!(labels(&c.state, 2).contains(&"Muted".into()));
    assert_eq!(undo[0]["op"], "mute");
    assert_eq!(undo[0]["on"], false);
    let before = queued(&c.state);
    undo_all(&c, &undo).await;
    assert!(queued(&c.state) > before);
    assert_eq!(container(&c.state, 2), "needs-answer");
    assert_eq!(
        num(&c.state, "SELECT muted FROM threads WHERE gm_thrid = ?1", 2),
        0
    );
    assert!(!labels(&c.state, 2).contains(&"Muted".into()));
    assert_eq!(
        num(
            &c.state,
            "SELECT needs_action FROM threads WHERE gm_thrid = ?1",
            2
        ),
        1
    );
    assert!(
        num(
            &c.state,
            "SELECT unread_count FROM threads WHERE gm_thrid = ?1",
            2
        ) > 0
    );
}

#[tokio::test]
async fn needs_toggles_and_undo_inverts() {
    let c = ctx();
    let (undo, _) = ok(&c, json!({"op":"needs","ids":["1","2"],"on":true})).await;
    assert_eq!(
        num(
            &c.state,
            "SELECT needs_action FROM threads WHERE gm_thrid = ?1",
            1
        ),
        1
    );
    // Thread 2 was already flagged: only thread 1 is in the undo.
    assert_eq!(undo, json!([{"op":"needs","ids":["1"],"on":false}]));
    undo_all(&c, &undo).await;
    assert_eq!(
        num(
            &c.state,
            "SELECT needs_action FROM threads WHERE gm_thrid = ?1",
            1
        ),
        0
    );
    assert_eq!(
        num(
            &c.state,
            "SELECT needs_action FROM threads WHERE gm_thrid = ?1",
            2
        ),
        1
    );
}

#[tokio::test]
async fn remind_sets_clears_and_undo_restores_the_old_time() {
    let c = ctx();
    let t1 = now_unix() + 3600;
    let t2 = now_unix() + 7200;
    let (undo, _) = ok(&c, json!({"op":"remind","ids":["1"],"at":t1})).await;
    assert_eq!(
        num(
            &c.state,
            "SELECT remind_at FROM threads WHERE gm_thrid = ?1",
            1
        ),
        t1
    );
    assert_eq!(undo, json!([{"op":"remind","ids":["1"],"at":0}]));
    let (undo2, _) = ok(&c, json!({"op":"remind","ids":["1"],"at":t2})).await;
    assert_eq!(undo2, json!([{"op":"remind","ids":["1"],"at":t1}]));
    undo_all(&c, &undo2).await;
    assert_eq!(
        num(
            &c.state,
            "SELECT remind_at FROM threads WHERE gm_thrid = ?1",
            1
        ),
        t1
    );
    undo_all(&c, &undo).await;
    assert_eq!(
        num(
            &c.state,
            "SELECT remind_at IS NULL FROM threads WHERE gm_thrid = ?1",
            1
        ),
        1
    );
    refused(
        &c,
        json!({"op":"remind","ids":["1"],"at":now_unix() - 10}),
        "bad_time",
    )
    .await;
}

#[tokio::test]
async fn project_add_creates_and_undo_removes() {
    let c = ctx();
    let (undo, rows) = ok(
        &c,
        json!({"op":"project","ids":["1","2"],"add":["Acme"],"remove":[]}),
    )
    .await;
    assert!(rows >= 1);
    assert!(labels(&c.state, 1).contains(&"Projects/Acme".into()));
    assert!(labels(&c.state, 2).contains(&"Projects/Acme".into()));
    assert_eq!(
        undo,
        json!([{"op":"project","ids":["1","2"],"add":[],"remove":["Acme"]}])
    );
    let before = queued(&c.state);
    undo_all(&c, &undo).await;
    assert!(queued(&c.state) > before);
    assert!(!labels(&c.state, 1).contains(&"Projects/Acme".into()));
    assert!(!labels(&c.state, 2).contains(&"Projects/Acme".into()));

    // A nested project made in Gmail is read-only.
    c.state
        .db
        .with_conn(|x| wf::add_gmail_label(x, "Projects/A/B"))
        .unwrap();
    refused(
        &c,
        json!({"op":"project","ids":["1"],"add":["A/B"],"remove":[]}),
        "conflict",
    )
    .await;
}

#[tokio::test]
async fn delete_after_schedules_cancels_and_undo_restores_date_and_container() {
    let c = ctx();
    let (undo, rows) = ok(&c, json!({"op":"delete_after","ids":["1"],"days":30})).await;
    assert!(rows >= 1);
    assert_eq!(container(&c.state, 1), "done");
    let want = da::label_for(now_unix(), 30);
    let l = labels(&c.state, 1);
    assert!(
        l.contains(&want) && l.contains(&da::TO_BE_DELETED.into()),
        "{l:?}"
    );
    undo_all(&c, &undo).await;
    assert_eq!(container(&c.state, 1), "needs-answer");
    assert_eq!(labels(&c.state, 1), vec!["Old".to_string(), "Work".into()]);

    // A rescheduled thread gets its old date back; a cancel too.
    ok(&c, json!({"op":"delete_after","ids":["2"],"days":10})).await;
    let first = labels(&c.state, 2);
    let (undo, _) = ok(&c, json!({"op":"delete_after","ids":["2"],"days":30})).await;
    assert_ne!(labels(&c.state, 2), first);
    let date = da::date_of(&da::label_for(now_unix(), 10)).unwrap();
    assert_eq!(undo[0]["restore"], date, "{undo}");
    undo_all(&c, &undo).await;
    assert_eq!(labels(&c.state, 2), first);
    let (undo, _) = ok(&c, json!({"op":"delete_after","ids":["2"],"days":0})).await;
    assert!(!labels(&c.state, 2).iter().any(|l| da::is_schedule_label(l)));
    assert_eq!(container(&c.state, 2), "done");
    undo_all(&c, &undo).await;
    assert_eq!(labels(&c.state, 2), first);

    for d in [-1, 3651] {
        refused(
            &c,
            json!({"op":"delete_after","ids":["1"],"days":d}),
            "bad_days",
        )
        .await;
    }
}

#[tokio::test]
async fn spam_hides_and_not_spam_undoes() {
    let c = ctx();
    let (undo, _) = ok(&c, json!({"op":"spam","ids":["3"]})).await;
    assert_eq!(
        num(
            &c.state,
            "SELECT trashed_at IS NOT NULL AND trash_dest = 'junk' FROM threads WHERE gm_thrid = ?1",
            3
        ),
        1
    );
    assert_eq!(undo, json!([{"op":"not_spam","ids":["3"]}]));
    let (undo2, _) = ok(&c, undo[0].clone()).await;
    assert_eq!(
        num(
            &c.state,
            "SELECT trashed_at IS NULL FROM threads WHERE gm_thrid = ?1",
            3
        ),
        1
    );
    assert_eq!(container(&c.state, 3), "feed");
    assert_eq!(undo2, json!([{"op":"spam","ids":["3"]}]));
}

#[tokio::test]
async fn stack_move_moves_saves_rule_and_undo_moves_back() {
    let c = ctx();
    let (undo, rows) = ok(
        &c,
        json!({"op":"stack_move","key":"github:a/b","from":"feed","to":"paper-trail"}),
    )
    .await;
    assert!(rows >= 1);
    assert_eq!(container(&c.state, 5), "paper-trail");
    assert_eq!(container(&c.state, 6), "paper-trail");
    let rule = c
        .state
        .db
        .with_conn(|x| smart_rules::find_stack_rule(x, "github:a/b"))
        .unwrap();
    assert_eq!(rule.map(|r| r.1), Some(Container::PaperTrail));
    assert_eq!(
        undo,
        json!([{"op":"move","ids":["5","6"],"to":"feed","always":false}])
    );
    undo_all(&c, &undo).await;
    assert_eq!(container(&c.state, 5), "feed");
    assert_eq!(container(&c.state, 6), "feed");
    // The rule stays (as on the web).
    assert!(
        c.state
            .db
            .with_conn(|x| smart_rules::find_stack_rule(x, "github:a/b"))
            .unwrap()
            .is_some()
    );

    // `always:false` moves without a rule.
    c.state
        .db
        .with_conn(|x| {
            if let Some((r, _)) = smart_rules::find_stack_rule(x, "github:a/b")? {
                smart_rules::delete(x, r.id)?;
            }
            Ok(())
        })
        .unwrap();
    ok(
        &c,
        json!({"op":"stack_move","key":"github:a/b","from":"feed","to":"needs-answer","always":false}),
    )
    .await;
    assert_eq!(container(&c.state, 5), "needs-answer");
    assert!(
        c.state
            .db
            .with_conn(|x| smart_rules::find_stack_rule(x, "github:a/b"))
            .unwrap()
            .is_none()
    );

    refused(
        &c,
        json!({"op":"stack_move","key":"github:a/b","from":"feed","to":"feed"}),
        "same_container",
    )
    .await;
}

#[tokio::test]
async fn spam_on_a_deleted_thread_is_refused() {
    let c = ctx();
    let (_, _) = ok(&c, json!({"op":"trash","ids":["3"]})).await;
    refused(&c, json!({"op":"spam","ids":["3"]}), "deleted").await;
}
