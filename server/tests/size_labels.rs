//! Gmail size labels (migration 042): live ingest, backfill of stored rows, and removal when a
//! thread leaves Done, against the fake Gmail server.

mod common;
#[path = "imap_queue/fake.rs"]
mod fake;

use std::sync::Arc;
use std::time::Duration;

use email_server::config::Config;
use email_server::db::size_labels;
use email_server::db::threads::{self, NewMessage, SyncState, upsert_message};
use email_server::db::{Container, Db};
use email_server::imap::ImapCommand;
use email_server::imap::client::ImapClient;
use email_server::imap::sync::{Timing, run_sync_with};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use tokio::sync::{broadcast, mpsc};

const CFG: &str = r#"
[server]
auth_token_env = "PATH"
[gmail]
username = "me@gmail.com"
app_password_env = "PATH"
"#;

const MIB: usize = 1024 * 1024;

fn state() -> (AppState, mpsc::Receiver<ImapCommand>) {
    let cfg = Arc::new(Config::from_toml_str(CFG).unwrap());
    let (ui_tx, _) = broadcast::channel(16);
    let (imap_tx, rx) = mpsc::channel(16);
    let s = AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    };
    (s, rx)
}

fn fast() -> Timing {
    Timing {
        idle: Duration::from_millis(300),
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

/// A raw message padded to `size` bytes.
fn big(size: usize) -> Vec<u8> {
    let mut raw = b"From: x@a.example\r\nTo: me@gmail.com\r\nSubject: big\r\n\r\n".to_vec();
    while raw.len() < size {
        raw.extend_from_slice(
            b"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcd\r\n",
        );
    }
    raw
}

fn label_of(state: &AppState, thrid: i64) -> Option<String> {
    state
        .db
        .with_conn(|c| {
            Ok(c.query_row(
                "SELECT size_label FROM threads WHERE gm_thrid = ?1",
                [thrid],
                |r| r.get::<_, Option<String>>(0),
            )?)
        })
        .unwrap()
}

fn store_with(srv: &fake::Fake, sign: &str, label: &str) -> bool {
    let needle = format!("{sign}X-GM-LABELS");
    srv.stores()
        .iter()
        .any(|s| s.contains(&needle) && s.contains(label))
}

fn fake_has_label(srv: &fake::Fake, uid: u32, label: &str) -> bool {
    srv.message(uid)
        .is_some_and(|m| m.labels.iter().any(|l| l == label))
}

#[tokio::test]
async fn live_ingest_labels_a_big_archived_thread() {
    let srv = fake::Fake::start().await;
    let (state, rx) = state();
    let client = ImapClient::plain("127.0.0.1", srv.addr().port(), "me@gmail.com");
    let worker = tokio::spawn(run_sync_with(state.clone(), rx, client, fast()));
    // Connected and idle on an empty mailbox; the message then arrives live.
    wait_for("worker idle", || {
        srv.commands().iter().any(|c| c.contains("IDLE"))
    })
    .await;
    srv.add_message(1, 1, 1001, &[], &big(2 * MIB));
    srv.push_exists();

    // Live mail from an unknown sender lands in the Screener: size recorded, no label.
    let size = |state: &AppState| {
        state
            .db
            .with_conn(|c| {
                Ok(c.query_row(
                    "SELECT size_bytes FROM threads WHERE gm_thrid = 1001",
                    [],
                    |r| r.get::<_, Option<i64>>(0),
                )
                .ok()
                .flatten())
            })
            .unwrap()
    };
    wait_for("size recorded at ingest", || size(&state).is_some()).await;
    assert!(size(&state).unwrap() > MIB as i64);
    assert_eq!(label_of(&state, 1001), None);
    assert!(!store_with(&srv, "+", "Size/"), "{:#?}", srv.stores());

    // Archived (Done): the size label is queued and stored in Gmail.
    state
        .db
        .with_conn(|c| threads::set_container(c, 1001, Container::Done))
        .unwrap();
    state.imap_tx.send(ImapCommand::Wake).await.unwrap();
    wait_for("size label stored", || {
        fake_has_label(&srv, 1, size_labels::LABEL_1)
    })
    .await;
    assert_eq!(label_of(&state, 1001).as_deref(), Some("Size/1MB+"));
    assert!(store_with(&srv, "+", "Size/1MB+"), "{:#?}", srv.stores());
    worker.abort();
}

#[tokio::test]
async fn backfill_fills_sizes_then_labels_and_sync_keeps_working() {
    let srv = fake::Fake::start().await;
    let (state, rx) = state();
    // Stored before 042: no sizes.
    for (id, thrid) in [(1_i64, 1001_i64), (2, 1002)] {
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
                upsert_message(conn, &m, Container::Done)?;
                conn.execute("UPDATE messages SET size = NULL", [])?;
                conn.execute("DELETE FROM app_kv WHERE key = 'size_backfill'", [])?;
                Ok(())
            })
            .unwrap();
    }
    synced(&state, 2);
    srv.add_message(1, 1, 1001, &[], &big(6 * MIB));
    srv.add_message(2, 2, 1002, &[], &big(2 * MIB / 4));
    let client = ImapClient::plain("127.0.0.1", srv.addr().port(), "me@gmail.com");
    let worker = tokio::spawn(run_sync_with(state.clone(), rx, client, fast()));

    wait_for("5MB label stored", || {
        fake_has_label(&srv, 1, size_labels::LABEL_5)
    })
    .await;
    let marker = state.db.with_conn(|c| size_labels::read_marker(c)).unwrap();
    assert!(marker.done, "{marker:?}");
    assert_eq!(label_of(&state, 1001).as_deref(), Some("Size/5MB+"));
    assert_eq!(label_of(&state, 1002), None, "small thread gets no label");
    let sizes: Vec<Option<i64>> = state
        .db
        .with_conn(|c| {
            let mut q = c.prepare("SELECT size FROM messages ORDER BY id")?;
            Ok(q.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?)
        })
        .unwrap();
    assert!(sizes.iter().all(Option::is_some), "{sizes:?}");
    assert!(!fake_has_label(&srv, 2, size_labels::LABEL_1));

    // Sync is not blocked: a new message still arrives afterwards.
    srv.add_message(3, 3, 1003, &["\\Inbox"], &big(1000));
    srv.push_exists();
    wait_for("new message ingested", || label_of_exists(&state, 1003)).await;
    worker.abort();
}

fn label_of_exists(state: &AppState, thrid: i64) -> bool {
    state
        .db
        .with_conn(|c| {
            Ok(c.query_row(
                "SELECT COUNT(*) FROM threads WHERE gm_thrid = ?1",
                [thrid],
                |r| r.get::<_, i64>(0),
            )? > 0)
        })
        .unwrap()
}

#[tokio::test]
async fn leaving_done_removes_the_size_label() {
    let srv = fake::Fake::start().await;
    let (state, rx) = state();
    srv.add_message(1, 1, 1001, &["c/done"], &big(2 * MIB));
    let client = ImapClient::plain("127.0.0.1", srv.addr().port(), "me@gmail.com");
    let worker = tokio::spawn(run_sync_with(state.clone(), rx, client, fast()));
    wait_for("size label stored", || {
        fake_has_label(&srv, 1, size_labels::LABEL_1)
    })
    .await;

    state
        .db
        .with_conn(|c| threads::set_container(c, 1001, Container::NeedsAnswer))
        .unwrap();
    state.imap_tx.send(ImapCommand::Wake).await.unwrap();

    wait_for("size label removed", || {
        !fake_has_label(&srv, 1, size_labels::LABEL_1)
    })
    .await;
    assert!(store_with(&srv, "-", "Size/1MB+"), "{:#?}", srv.stores());
    assert_eq!(label_of(&state, 1001), None);
    worker.abort();
}
