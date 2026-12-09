//! v20 WP-B: durable IMAP command queue (`imap_queue`), retry / park, `/sync/problems`,
//! SSE `resync`, and the worker against a fake Gmail IMAP server (`imap_queue/fake.rs`).

mod common;
#[path = "imap_queue/fake.rs"]
mod fake;

use common::{cookie, router};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use email_server::config::Config;
use email_server::db::imap_queue::{self, MAX_TRIES};
use email_server::db::threads::{self, NewMessage, SyncState, upsert_message};
use email_server::db::{Container, Db};
use email_server::imap::ImapCommand;
use email_server::imap::client::ImapClient;
use email_server::imap::sync::{Timing, run_sync_with};
use email_server::sender::SenderRegistry;
use email_server::web::{AppState, UiEvent};
use http_body_util::BodyExt;
use tokio::sync::{broadcast, mpsc};
use tower::ServiceExt;

const CFG: &str = r#"
[server]
auth_token_env = "PATH"
[gmail]
username = "me@gmail.com"
app_password_env = "PATH"
[providers.cf]
type = "cloudflare"
account_id = "a"
api_token_env = "X"
[[identities]]
email = "me@a.com"
provider = "cf"
"#;

fn state_with(db: Db, imap_cap: usize, ui_cap: usize) -> (AppState, mpsc::Receiver<ImapCommand>) {
    let cfg = Arc::new(Config::from_toml_str(CFG).unwrap());
    let (ui_tx, _) = broadcast::channel(ui_cap);
    let (imap_tx, imap_rx) = mpsc::channel(imap_cap);
    let state = AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db,
        ui_tx,
        imap_tx,
    };
    (state, imap_rx)
}

/// One stored message per thread: uid = msgid = thrid - 1000.
fn add(state: &AppState, thrid: i64, c: Container) {
    let id = thrid - 1000;
    state
        .db
        .with_conn(|conn| {
            let m = NewMessage {
                gm_msgid: id,
                gm_thrid: thrid,
                imap_uid: id as u32,
                message_id_header: format!("<m{id}@x>"),
                from_addr: "x@a.example".into(),
                subject: format!("s{id}"),
                body_text: "hi".into(),
                received_at: 1_700_000_000 + id,
                ..Default::default()
            };
            upsert_message(conn, &m, c)?;
            Ok(())
        })
        .unwrap();
}

async fn send(app: &Router, req: Request<Body>) -> (StatusCode, String) {
    let res = app.clone().oneshot(req).await.unwrap();
    let st = res.status();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (st, String::from_utf8_lossy(&b).into_owned())
}

async fn post(app: &Router, uri: &str, body: &str) -> (StatusCode, String) {
    let req = Request::post(uri)
        .header(header::COOKIE, cookie())
        .header(header::ACCEPT, "application/json")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(body.to_string()))
        .unwrap();
    send(app, req).await
}

async fn get_json(app: &Router, uri: &str) -> serde_json::Value {
    let req = Request::get(uri)
        .header(header::COOKIE, cookie())
        .header(header::ACCEPT, "application/json")
        .body(Body::empty())
        .unwrap();
    let (st, body) = send(app, req).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    serde_json::from_str(&body).unwrap()
}

fn queued(state: &AppState) -> i64 {
    state.db.with_conn(|c| imap_queue::count(c)).unwrap()
}

#[tokio::test]
async fn a_full_channel_loses_nothing() {
    let (state, _rx) = state_with(Db::open_in_memory().unwrap(), 1, 16);
    let app = router(state.clone());
    for t in 1001..=1005 {
        add(&state, t, Container::NeedsAnswer);
    }
    // Nobody reads the channel (capacity 1): every move still lands in the table.
    for t in 1001..=1005 {
        let (st, body) = post(&app, &format!("/threads/{t}/container"), "container=done").await;
        assert_eq!(st, StatusCode::OK, "{body}");
    }
    assert_eq!(queued(&state), 5);
    let threads = state
        .db
        .with_conn(|c| imap_queue::queued_label_threads(c))
        .unwrap();
    assert_eq!(threads.len(), 5);
}

#[tokio::test]
async fn queue_survives_a_restart() {
    let dir = std::env::temp_dir().join(format!("imapq-{}", uuid::Uuid::new_v4()));
    let path = dir.join("mail.db");
    {
        let (state, _rx) = state_with(Db::open(&path).unwrap(), 1, 16);
        let app = router(state.clone());
        add(&state, 1001, Container::NeedsAnswer);
        let (st, _) = post(&app, "/threads/1001/container", "container=feed").await;
        assert_eq!(st, StatusCode::OK);
    }
    let db = Db::open(&path).unwrap();
    let rows = db.with_conn(|c| imap_queue::due(c, i64::MAX, 10)).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].gm_thrid, Some(1001));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn parked_rows_are_listed_retried_and_dropped() {
    let (state, mut rx) = state_with(Db::open_in_memory().unwrap(), 8, 16);
    let app = router(state.clone());
    add(&state, 1001, Container::NeedsAnswer);
    let (a, b) = state
        .db
        .with_conn(|c| {
            let op = imap_queue::Op::Labels {
                uids: vec![1],
                add: vec!["Bad/Label".into()],
                remove: vec![],
            };
            let a = imap_queue::push(c, Some(1001), &op, 10)?;
            let b = imap_queue::push(c, None, &op, 11)?;
            for _ in 0..MAX_TRIES {
                imap_queue::failed(c, &[a, b], "NO [CANNOT] rejected", 20)?;
            }
            Ok((a, b))
        })
        .unwrap();
    let j = get_json(&app, "/sync/problems").await;
    assert_eq!(j["count"], 2);
    assert_eq!(j["problems"][0]["id"], a);
    assert_eq!(j["problems"][0]["subject"], "s1");
    assert_eq!(j["problems"][0]["last_error"], "NO [CANNOT] rejected");
    assert_eq!(j["problems"][0]["add"][0], "Bad/Label");

    // HTML page for the pane.
    let req = Request::get("/sync/problems")
        .header(header::COOKIE, cookie())
        .body(Body::empty())
        .unwrap();
    let (st, html) = send(&app, req).await;
    assert_eq!(st, StatusCode::OK);
    assert!(html.contains("Sync problems") && html.contains("NO [CANNOT] rejected"));
    assert!(html.contains(r#"data-id=""#));

    let (st, body) = post(&app, "/sync/problems", &format!("id={a}&action=retry")).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let j: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(j["count"], 1);
    assert!(matches!(rx.try_recv(), Ok(ImapCommand::Wake)));
    let due = state.db.with_conn(|c| imap_queue::due(c, 0, 10)).unwrap();
    assert_eq!((due.len(), due[0].id, due[0].tries), (1, a, 0));

    let (st, _) = post(&app, "/sync/problems", &format!("id={b}&action=drop")).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(queued(&state), 1);
    let (st, _) = post(&app, "/sync/problems", &format!("id={b}&action=drop")).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let (st, _) = post(&app, "/sync/problems", "id=all&action=explode").await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn lagged_events_stream_sends_resync() {
    let (state, _rx) = state_with(Db::open_in_memory().unwrap(), 8, 2);
    let app = router(state.clone());
    let req = Request::get("/events")
        .header(header::COOKIE, cookie())
        .body(Body::empty())
        .unwrap();
    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    // The stream subscribed when the handler ran: overflow its 2-slot buffer.
    for gm_thrid in 0..6 {
        let _ = state.ui_tx.send(UiEvent::ThreadUpdated { gm_thrid });
    }
    let mut body = res.into_body();
    let mut seen = String::new();
    let found = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(Ok(frame)) = body.frame().await {
            if let Some(d) = frame.data_ref() {
                seen.push_str(&String::from_utf8_lossy(d));
                if seen.contains("event: resync") {
                    return true;
                }
            }
        }
        false
    })
    .await;
    assert_eq!(found, Ok(true), "{seen}");
}

// ---- Worker against the fake IMAP server ---------------------------------------------------

/// Local state as if the mailbox was synced up to `last_uid` (no backfill on connect).
fn synced(state: &AppState, last_uid: u32) {
    state
        .db
        .with_conn(|c| {
            threads::set_sync_state(
                c,
                "[Gmail]/All Mail",
                SyncState {
                    uid_validity: 1,
                    last_uid,
                    highest_modseq: 1,
                },
            )
        })
        .unwrap();
}

fn fast() -> Timing {
    Timing {
        idle: Duration::from_millis(500),
        done: Duration::from_millis(500),
        backoff_min: Duration::from_millis(100),
        ..Timing::default()
    }
}

async fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
    let end = tokio::time::Instant::now() + Duration::from_secs(20);
    while !f() {
        assert!(
            tokio::time::Instant::now() < end,
            "timed out waiting for {what}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

const RAW: &[u8] = b"From: x@a.example\r\nTo: me@gmail.com\r\nSubject: s\r\n\r\nhi\r\n";

#[tokio::test]
async fn two_hundred_moves_are_at_most_four_stores() {
    let srv = fake::Fake::start().await;
    let (state, rx) = state_with(Db::open_in_memory().unwrap(), 64, 64);
    let app = router(state.clone());
    for t in 1001..=1200 {
        add(&state, t, Container::NeedsAnswer);
        let id = (t - 1000) as u32;
        srv.add_message(id, id as u64, t as u64, &["\\Inbox", "c/needs-answer"], RAW);
    }
    synced(&state, 200);
    // 200 single moves (e.g. `e` on 200 rows) while the worker is offline: 400 STOREs before v20.
    for t in 1001..=1200 {
        let (st, _) = post(&app, &format!("/threads/{t}/container"), "container=done").await;
        assert_eq!(st, StatusCode::OK);
    }
    assert_eq!(queued(&state), 200);
    let client = ImapClient::plain("127.0.0.1", srv.addr().port(), "me@gmail.com");
    let worker = tokio::spawn(run_sync_with(state.clone(), rx, client, fast()));
    wait_for("queue drained", || queued(&state) == 0).await;
    let stores = srv.stores();
    assert!(!stores.is_empty() && stores.len() <= 4, "{stores:#?}");
    worker.abort();
}

#[tokio::test]
async fn refused_store_backs_off_and_is_retried_alone() {
    let srv = fake::Fake::start().await;
    let (state, rx) = state_with(Db::open_in_memory().unwrap(), 64, 64);
    for t in [1001, 1002] {
        add(&state, t, Container::NeedsAnswer);
        let id = (t - 1000) as u32;
        srv.add_message(id, id as u64, t as u64, &["\\Inbox"], RAW);
    }
    synced(&state, 2);
    srv.reject_store_matching(Some("Bad".into()));
    state
        .db
        .with_conn(|c| {
            for (t, uid, label) in [(1001, 1, "Good"), (1002, 2, "Bad")] {
                let op = imap_queue::Op::Labels {
                    uids: vec![uid],
                    add: vec![label.into()],
                    remove: vec![],
                };
                imap_queue::push(c, Some(t), &op, 0)?;
            }
            // Same label: these two merge into one STORE.
            let op = |uid| imap_queue::Op::Flags {
                uids: vec![uid],
                add: vec!["\\Seen".into()],
                remove: vec![],
            };
            imap_queue::push(c, None, &op(1), 0)?;
            imap_queue::push(c, None, &op(2), 0)?;
            Ok(())
        })
        .unwrap();
    let client = ImapClient::plain("127.0.0.1", srv.addr().port(), "me@gmail.com");
    let worker = tokio::spawn(run_sync_with(state.clone(), rx, client, fast()));
    wait_for("good rows sent", || queued(&state) == 1).await;
    let row = state
        .db
        .with_conn(|c| imap_queue::due(c, i64::MAX, 10))
        .unwrap();
    assert_eq!(row.len(), 1);
    assert_eq!(row[0].tries, 1);
    assert!(
        row[0].next_at >= email_server::db::now_unix() + 100,
        "backoff ~120 s"
    );
    assert!(
        row[0]
            .last_error
            .as_deref()
            .unwrap_or("")
            .contains("rejected")
    );
    let flag_stores = srv.stores().iter().filter(|s| s.contains("FLAGS")).count();
    assert_eq!(flag_stores, 1, "{:#?}", srv.stores());
    worker.abort();
}

#[tokio::test]
async fn silent_server_is_left_and_reconnected() {
    let srv = fake::Fake::start().await;
    let (state, rx) = state_with(Db::open_in_memory().unwrap(), 64, 64);
    synced(&state, 0);
    let client = ImapClient::plain("127.0.0.1", srv.addr().port(), "me@gmail.com");
    let worker = tokio::spawn(run_sync_with(state.clone(), rx, client, fast()));
    wait_for("first IDLE", || {
        srv.commands().iter().any(|c| c.contains("IDLE"))
    })
    .await;
    // Half-open socket: no FIN, no answers. The DONE timeout notices and reconnects.
    srv.go_silent();
    wait_for("reconnect", || srv.logins().len() >= 2).await;
    worker.abort();
}

#[tokio::test]
async fn workflow_ops_land_in_the_table_in_request_order() {
    // Capacity 1, nobody reads: `queue_ops` (label edits, bulk, timers) must not go over the
    // channel, or its rows get ids only when the worker absorbs them (after later inserts).
    let (state, _rx) = state_with(Db::open_in_memory().unwrap(), 1, 16);
    let app = router(state.clone());
    add(&state, 1001, Container::NeedsAnswer);
    let (st, body) = post(&app, "/threads/1001/labels", "label=Work&op=add").await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let (st, body) = post(&app, "/threads/1001/container", "container=done").await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let ops: Vec<String> = state
        .db
        .with_conn(|c| imap_queue::due(c, i64::MAX, 10))
        .unwrap()
        .into_iter()
        .map(|r| format!("{:?}", r.op))
        .collect();
    assert_eq!(ops.len(), 2, "{ops:?}");
    assert!(ops[0].contains("Work"), "label row first: {ops:?}");
}

#[test]
fn accepted_seen_row_drops_parked_seen_rows_on_a_subset_only() {
    let db = Db::open_in_memory().unwrap();
    db.with_conn(|c| {
        let flags = |uids: &[u32], flag: &str| imap_queue::Op::Flags {
            uids: uids.to_vec(),
            add: vec![flag.into()],
            remove: vec![],
        };
        let park = |c: &rusqlite::Connection, id| {
            for _ in 0..MAX_TRIES {
                imap_queue::failed(c, &[id], "NO", 0)?;
            }
            Ok::<_, email_server::db::DbError>(())
        };
        let seen = imap_queue::push(c, None, &flags(&[3, 4], "\\Seen"), 0)?;
        let flagged = imap_queue::push(c, None, &flags(&[3], "\\Flagged"), 0)?;
        let wide = imap_queue::push(c, None, &flags(&[3, 4, 5, 6], "\\Seen"), 0)?;
        for id in [seen, flagged, wide] {
            park(c, id)?;
        }
        assert_eq!(imap_queue::count_parked(c)?, 3);
        // Newer accepted +\Seen over a superset of the first row's UIDs.
        let acc = imap_queue::push(c, None, &flags(&[2, 3, 4, 5], "\\Seen"), 0)?;
        imap_queue::done(c, &[acc])?;
        let left: Vec<i64> = imap_queue::parked(c)?.into_iter().map(|r| r.id).collect();
        assert_eq!(
            left,
            vec![flagged, wide],
            "other flag and wider UID set kept"
        );
        Ok(())
    })
    .unwrap();
}

/// fix WP-4 item 5: a MoveOut and an APPEND requested while the worker was down (only the
/// write-ahead rows exist, the channel copies are gone) run on connect; Gmail's answer drops
/// the rows.
#[tokio::test]
async fn move_out_and_append_rows_run_after_a_restart() {
    use email_server::db::imap_jobs::{self, Job};
    use email_server::imap::MoveDest;
    let srv = fake::Fake::start().await;
    let (state, rx) = state_with(Db::open_in_memory().unwrap(), 8, 8);
    add(&state, 1001, Container::Done);
    srv.add_message(1, 1, 1001, &["c/done"], RAW);
    synced(&state, 1);
    state
        .db
        .with_conn(|c| {
            imap_jobs::put(
                c,
                &Job::MoveOut {
                    gm_thrid: 1001,
                    uids: vec![1],
                    dest: MoveDest::Trash,
                },
                None,
                0,
            )?;
            imap_jobs::put(
                c,
                &Job::AppendSent {
                    outbox_id: "o1".into(),
                    message_id: "<sent-1@x>".into(),
                },
                Some(b"Message-ID: <sent-1@x>\r\nSubject: s\r\n\r\nhi\r\n"),
                0,
            )?;
            Ok(())
        })
        .unwrap();
    let client = ImapClient::plain("127.0.0.1", srv.addr().port(), "me@gmail.com");
    let worker = tokio::spawn(run_sync_with(state.clone(), rx, client, fast()));
    let jobs = || state.db.with_conn(|c| imap_jobs::count(c)).unwrap();
    wait_for("jobs drained", || jobs() == 0).await;
    let cmds = srv.commands();
    assert!(cmds.iter().any(|c| c.contains("UID MOVE")), "{cmds:#?}");
    assert!(cmds.iter().any(|c| c.starts_with("APPEND")), "{cmds:#?}");
    worker.abort();
}

/// Gmail Drafts APPEND on a write-ahead row: a leftover row runs on connect, appends once when
/// the copy is absent, skips when it is already there (crash after Gmail's OK), and in both
/// cases removes the row and records the mirror in `gmail_drafts`.
#[tokio::test]
async fn draft_append_rows_run_after_a_restart_without_duplicates() {
    use email_server::db::imap_jobs::{self, Job};
    let srv = fake::Fake::start().await;
    let (state, rx) = state_with(Db::open_in_memory().unwrap(), 8, 8);
    synced(&state, 1);
    // "have" was appended before the crash; "fresh" never reached Gmail.
    srv.add_message(
        1,
        1,
        1,
        &["\\Draft"],
        b"Message-ID: <have@x>\r\nSubject: s\r\n\r\nhi\r\n",
    );
    state
        .db
        .with_conn(|c| {
            for (key, mid) in [("have", "<have@x>"), ("fresh", "<fresh@x>")] {
                c.execute(
                    "INSERT INTO drafts (key, body, fields, updated_at, rev, saved_at)
                     VALUES (?1, 'b', '{}', 1, 4, 1)",
                    [key],
                )?;
                let raw = format!("Message-ID: {mid}\r\nSubject: s\r\n\r\nhi\r\n");
                imap_jobs::put(
                    c,
                    &Job::AppendDraft {
                        key: key.into(),
                        rev: 4,
                        message_id: mid.into(),
                    },
                    Some(raw.as_bytes()),
                    0,
                )?;
            }
            // A pending row keeps the draft from being built a second time.
            assert!(email_server::db::gmail_drafts::due(c, i64::MAX, 0)?.is_empty());
            Ok(())
        })
        .unwrap();
    let client = ImapClient::plain("127.0.0.1", srv.addr().port(), "me@gmail.com");
    let worker = tokio::spawn(run_sync_with(state.clone(), rx, client, fast()));
    let jobs = || state.db.with_conn(|c| imap_jobs::count(c)).unwrap();
    wait_for("jobs drained", || jobs() == 0).await;
    let appends = srv
        .commands()
        .iter()
        .filter(|c| c.starts_with("APPEND"))
        .count();
    assert_eq!(appends, 1, "{:#?}", srv.commands());
    for (key, mid) in [("have", "<have@x>"), ("fresh", "<fresh@x>")] {
        let row: (i64, String) = state
            .db
            .with_conn(|c| {
                Ok(c.query_row(
                    "SELECT synced_rev, message_id FROM gmail_drafts WHERE key = ?1",
                    [key],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?)
            })
            .unwrap();
        assert_eq!(row, (4, mid.to_string()));
    }
    worker.abort();
}
