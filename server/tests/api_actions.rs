//! Mobile API `POST /api/v1/actions`: per op state, queued `imap_queue` row, `undo` restores
//! the old state, a failing op does not stop the next.

mod common;
use common::router;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db, workflow as wf};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use email_server::workflow::Group;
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
    let (imap_tx, rx) = mpsc::channel(64);
    let state = AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    };
    let rows = [
        (1, Container::NeedsAnswer, "a@x.com"),
        (2, Container::NeedsAnswer, "b@x.com"),
        (3, Container::Screener, "new@x.com"),
        (5, Container::Feed, "n@gh.com"),
        (6, Container::Feed, "n@gh.com"),
    ];
    for (id, c, from) in rows {
        state
            .db
            .with_conn(|conn| {
                let m = NewMessage {
                    gm_msgid: id,
                    gm_thrid: id,
                    imap_uid: id as u32,
                    message_id_header: format!("<m{id}@x>"),
                    from_addr: from.into(),
                    subject: format!("s{id}"),
                    body_text: "hello".into(),
                    labels: vec!["\\Inbox".into()],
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

#[tokio::test]
async fn done_and_move_queue_labels_and_undo_restores() {
    let c = ctx();
    let (undo, rows) = ok(&c, json!({"op":"done","ids":["1","2"]})).await;
    assert_eq!(container(&c.state, 1), "done");
    assert_eq!(container(&c.state, 2), "done");
    assert!(rows >= 1);
    let (st, v) = actions(&c.app, undo).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(v["results"][0]["ok"], true, "{v}");
    assert_eq!(container(&c.state, 1), "needs-answer");

    // move without a rule (always false) and with the default.
    let (undo, rows) = ok(
        &c,
        json!({"op":"move","ids":["1"],"to":"waiting","always":false}),
    )
    .await;
    assert_eq!(container(&c.state, 1), "waiting");
    assert!(rows >= 1);
    assert_eq!(undo[0]["to"], "needs-answer");
    let (_, _) = ok(&c, undo[0].clone()).await;
    assert_eq!(container(&c.state, 1), "needs-answer");

    // default `always`: a sorting target saves a sender rule.
    ok(&c, json!({"op":"move","ids":["2"],"to":"feed"})).await;
    assert_eq!(container(&c.state, 2), "feed");
    let rules: i64 = q(&c.state, |c| {
        c.query_row("SELECT count(*) FROM sender_rules", [], |r| r.get(0))
    });
    assert_eq!(rules, 1);
}

#[tokio::test]
async fn trash_untrash_round_trip() {
    let c = ctx();
    let (undo, _) = ok(&c, json!({"op":"trash","ids":["1"]})).await;
    assert_eq!(
        num(
            &c.state,
            "SELECT trashed_at IS NOT NULL FROM threads WHERE gm_thrid = ?1",
            1
        ),
        1
    );
    assert_eq!(undo[0]["op"], "untrash");
    let (undo, _) = ok(&c, undo[0].clone()).await;
    assert_eq!(
        num(
            &c.state,
            "SELECT trashed_at IS NOT NULL FROM threads WHERE gm_thrid = ?1",
            1
        ),
        0
    );
    assert_eq!(undo[0]["op"], "trash");
}

#[tokio::test]
async fn read_unread_queue_flags_and_invert() {
    let c = ctx();
    let (undo, rows) = ok(&c, json!({"op":"read","ids":["1"]})).await;
    assert_eq!(
        num(
            &c.state,
            "SELECT unread_count FROM threads WHERE gm_thrid = ?1",
            1
        ),
        0
    );
    assert_eq!(rows, 1);
    assert_eq!(undo[0]["op"], "unread");
    let (undo, rows) = ok(&c, undo[0].clone()).await;
    assert_eq!(
        num(
            &c.state,
            "SELECT unread_count FROM threads WHERE gm_thrid = ?1",
            1
        ),
        1
    );
    assert_eq!(rows, 1);
    assert_eq!(undo[0]["op"], "read");
}

#[tokio::test]
async fn snooze_unsnooze_and_undo() {
    let c = ctx();
    let until = email_server::db::now_unix() + 3600;
    let (undo, rows) = ok(&c, json!({"op":"snooze","ids":["1"],"until":until})).await;
    assert!(rows >= 1);
    assert_eq!(container(&c.state, 1), "done");
    assert_eq!(
        num(
            &c.state,
            "SELECT snoozed_until FROM threads WHERE gm_thrid = ?1",
            1
        ),
        until
    );
    assert_eq!(undo[0]["op"], "unsnooze");
    let (undo, _) = ok(&c, undo[0].clone()).await;
    assert_eq!(container(&c.state, 1), "needs-answer");
    assert_eq!(
        num(
            &c.state,
            "SELECT snoozed_until IS NULL FROM threads WHERE gm_thrid = ?1",
            1
        ),
        1
    );
    assert_eq!(undo[0]["op"], "snooze", "undo of the wake snoozes again");
    assert_eq!(undo[0]["until"], until);
    // Unsnooze of a snoozed thread returns a snooze with the old time as undo.
    ok(&c, json!({"op":"snooze","ids":["2"],"until":until})).await;
    let (undo, _) = ok(&c, json!({"op":"unsnooze","ids":["2"]})).await;
    assert_eq!(undo[0]["op"], "snooze");
    assert_eq!(undo[0]["until"], until);
}

#[tokio::test]
async fn todo_and_aside_toggle_with_undo() {
    let c = ctx();
    let (undo, rows) = ok(&c, json!({"op":"todo","ids":["1"],"on":true})).await;
    assert!(rows >= 1);
    assert_eq!(container(&c.state, 1), "done");
    assert_eq!(undo[0]["on"], false);
    ok(&c, undo[0].clone()).await;
    assert_eq!(container(&c.state, 1), "needs-answer");

    let (undo, rows) = ok(&c, json!({"op":"aside","ids":["2"],"on":true})).await;
    assert!(rows >= 1);
    assert_eq!(
        num(
            &c.state,
            "SELECT pinned FROM threads WHERE gm_thrid = ?1",
            2
        ),
        1
    );
    ok(&c, undo[0].clone()).await;
    assert_eq!(
        num(
            &c.state,
            "SELECT pinned FROM threads WHERE gm_thrid = ?1",
            2
        ),
        0
    );
}

#[tokio::test]
async fn screen_allows_sender_and_undo_returns_to_screener() {
    let c = ctx();
    let (undo, rows) = ok(
        &c,
        json!({"op":"screen","addr":"New@x.com","decision":"allow","target":"feed"}),
    )
    .await;
    assert!(rows >= 1);
    assert_eq!(container(&c.state, 3), "feed");
    assert_eq!(undo[0]["to"], "screener");
    ok(&c, undo[0].clone()).await;
    assert_eq!(container(&c.state, 3), "screener");
}

#[tokio::test]
async fn stack_done_and_stack_trash() {
    let c = ctx();
    let (undo, rows) = ok(
        &c,
        json!({"op":"stack_done","key":"github:a/b","from":"feed"}),
    )
    .await;
    assert!(rows >= 1);
    assert_eq!(container(&c.state, 5), "done");
    assert_eq!(container(&c.state, 6), "done");
    assert_eq!(undo[0]["to"], "feed");
    ok(&c, undo[0].clone()).await;
    assert_eq!(container(&c.state, 5), "feed");

    let (undo, _) = ok(
        &c,
        json!({"op":"stack_trash","key":"github:a/b","from":"feed"}),
    )
    .await;
    for t in [5, 6] {
        assert_eq!(
            num(
                &c.state,
                "SELECT trashed_at IS NOT NULL FROM threads WHERE gm_thrid = ?1",
                t
            ),
            1
        );
    }
    assert_eq!(undo[0]["op"], "untrash");
}

#[tokio::test]
async fn a_failing_op_does_not_stop_the_next_and_totals_follow() {
    let c = ctx();
    let (st, v) = actions(
        &c.app,
        json!([
            {"op":"done","ids":["999"]},
            {"op":"done","ids":["x"]},
            {"op":"move","ids":["1"],"to":"nowhere"},
            {"op":"done","ids":["1"]}
        ]),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let r = v["results"].as_array().unwrap();
    assert_eq!(r.len(), 4);
    for x in r.iter().take(3) {
        assert_eq!(x["ok"], false, "{v}");
        assert!(x["error"].is_string());
    }
    assert_eq!(r[3]["ok"], true);
    assert_eq!(container(&c.state, 1), "done");
    assert_eq!(v["counts"]["done"]["total"], 1);
    assert!(v["open"].is_i64() && v["needs_you"].is_i64());
}

#[tokio::test]
async fn more_than_fifty_ops_is_a_400() {
    let c = ctx();
    let ops: Vec<Value> = (0..51).map(|_| json!({"op":"read","ids":["1"]})).collect();
    let (st, v) = actions(&c.app, Value::Array(ops)).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(v["error"]["code"], "too_many_ops");
}

#[tokio::test]
async fn a_op_failing_partway_reports_the_undo_of_the_ids_already_applied() {
    let c = ctx();
    let (st, v) = actions(&c.app, json!([{"op":"done","ids":["1","999"]}])).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let r = &v["results"][0];
    assert_eq!(r["ok"], false, "{v}");
    assert!(r["error"].is_string());
    assert_eq!(container(&c.state, 1), "done");
    let undo = r["undo"].as_array().expect("partial undo");
    assert_eq!(undo.len(), 1);
    assert_eq!(undo[0]["op"], "move");
    assert_eq!(undo[0]["ids"], json!(["1"]));
    assert_eq!(undo[0]["to"], "needs-answer");
}

#[tokio::test]
async fn snooze_wakes_the_worker_once() {
    let mut c = ctx();
    let until = email_server::db::now_unix() + 3600;
    let (st, v) = actions(&c.app, json!([{"op":"snooze","ids":["1"],"until":until}])).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let mut wakes = 0;
    while let Ok(cmd) = c._rx.try_recv() {
        if matches!(cmd, email_server::imap::ImapCommand::Wake) {
            wakes += 1;
        }
    }
    assert_eq!(wakes, 1);
}

#[tokio::test]
async fn done_completes_a_todo_and_undo_makes_it_a_todo_again() {
    let c = ctx();
    ok(&c, json!({"op":"todo","ids":["1"],"on":true})).await;
    let todo = |c: &Ctx| {
        num(
            &c.state,
            "SELECT count(*) FROM thread_labels WHERE gm_thrid = ?1 AND label = 'To do'",
            1,
        )
    };
    assert_eq!(todo(&c), 1);
    let (undo, _) = ok(&c, json!({"op":"done","ids":["1"]})).await;
    assert_eq!(todo(&c), 0);
    assert_eq!(container(&c.state, 1), "done");
    assert_eq!(undo[0]["op"], "todo", "{undo}");
    assert_eq!(undo[0]["on"], true);
    assert_eq!(undo[0]["prev"], "needs-answer");
    let (st, v) = actions(&c.app, undo).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(v["results"][0]["ok"], true, "{v}");
    assert_eq!(todo(&c), 1);
    assert_eq!(container(&c.state, 1), "done");
}
