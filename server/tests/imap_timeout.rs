//! v21 WP-E (X1): IMAP timeouts. A server that stops answering (socket open, no FIN) at
//! LOGIN, at a STORE or at a body FETCH is left within the matching `Timing` bound; the worker
//! reconnects, queued rows stay and are applied, request / reply commands get `IMAP_OFFLINE`.
//! Also the backfill marker `app_kv['backfill']` across an interrupted backfill.

#[path = "imap_queue/fake.rs"]
mod fake;

use std::sync::Arc;
use std::time::Duration;

use email_server::config::Config;
use email_server::db::imap_queue;
use email_server::db::threads::{self, NewMessage, SyncState, upsert_message};
use email_server::db::{Container, Db};
use email_server::imap::client::ImapClient;
use email_server::imap::sync::{Backfill, Timing, read_backfill, run_sync_with};
use email_server::imap::{IMAP_OFFLINE, ImapCommand};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use tokio::sync::{broadcast, mpsc, oneshot};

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

const RAW: &[u8] = b"From: x@a.example\r\nTo: me@gmail.com\r\nSubject: s\r\n\r\nhi\r\n";

fn state() -> (
    AppState,
    mpsc::Sender<ImapCommand>,
    mpsc::Receiver<ImapCommand>,
) {
    let cfg = Arc::new(Config::from_toml_str(CFG).unwrap());
    let (ui_tx, _) = broadcast::channel(256);
    let (imap_tx, imap_rx) = mpsc::channel(64);
    let state = AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx: imap_tx.clone(),
    };
    (state, imap_tx, imap_rx)
}

/// One stored message per thread: uid = msgid = thrid - 1000.
fn add(state: &AppState, thrid: i64) {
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
            upsert_message(conn, &m, Container::NeedsAnswer)?;
            Ok(())
        })
        .unwrap();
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

/// Short bounds: IDLE re-issue stays long so only the bound under test can fire.
fn fast() -> Timing {
    Timing {
        idle: Duration::from_secs(5),
        done: Duration::from_millis(500),
        backoff_min: Duration::from_millis(100),
        login: Duration::from_millis(200),
        command: Duration::from_millis(200),
        fetch: Duration::from_millis(200),
        ..Timing::default()
    }
}

async fn wait_for(what: &str, limit: Duration, mut f: impl FnMut() -> bool) -> Duration {
    let start = tokio::time::Instant::now();
    while !f() {
        assert!(start.elapsed() < limit, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    start.elapsed()
}

fn queued(state: &AppState) -> i64 {
    state.db.with_conn(|c| imap_queue::count(c)).unwrap()
}

fn push_label(state: &AppState, thrid: i64, uid: u32, label: &str) {
    state
        .db
        .with_conn(|c| {
            let op = imap_queue::Op::Labels {
                uids: vec![uid],
                add: vec![label.into()],
                remove: vec![],
            };
            imap_queue::push(c, Some(thrid), &op, 0)
        })
        .unwrap();
}

fn has_label(srv: &fake::Fake, uid: u32, label: &str) -> bool {
    srv.message(uid)
        .is_some_and(|m| m.labels.iter().any(|l| l == label))
}

fn stored(state: &AppState, gm_msgid: i64) -> bool {
    state
        .db
        .with_conn(|c| threads::message_exists(c, gm_msgid))
        .unwrap()
}

fn client(srv: &fake::Fake) -> ImapClient {
    ImapClient::plain("127.0.0.1", srv.port(), "me@gmail.com")
}

#[test]
fn default_bounds() {
    let t = Timing::default();
    assert_eq!(t.login, Duration::from_secs(30));
    assert_eq!(t.command, Duration::from_secs(60));
    assert_eq!(t.fetch, Duration::from_secs(300));
}

#[tokio::test]
async fn silent_store_reconnects_and_the_row_is_applied() {
    let srv = fake::Fake::start().await;
    let (state, _tx, rx) = state();
    add(&state, 1001);
    srv.add_message(1, 1, 1001, &["\\Inbox"], RAW);
    synced(&state, 1);
    push_label(&state, 1001, 1, "Work");
    srv.silent_on("UID STORE");
    let worker = tokio::spawn(run_sync_with(state.clone(), rx, client(&srv), fast()));
    wait_for(
        "row applied after reconnect",
        Duration::from_secs(10),
        || queued(&state) == 0,
    )
    .await;
    assert!(srv.logins().len() >= 2, "reconnected");
    assert!(srv.stores().len() >= 2, "{:#?}", srv.stores());
    assert!(has_label(&srv, 1, "Work"));
    worker.abort();
}

#[tokio::test]
async fn silent_login_reconnects_and_the_row_is_applied() {
    let srv = fake::Fake::start().await;
    let (state, _tx, rx) = state();
    add(&state, 1001);
    srv.add_message(1, 1, 1001, &["\\Inbox"], RAW);
    synced(&state, 1);
    push_label(&state, 1001, 1, "Work");
    srv.silent_on("LOGIN");
    let worker = tokio::spawn(run_sync_with(state.clone(), rx, client(&srv), fast()));
    wait_for(
        "row applied after reconnect",
        Duration::from_secs(10),
        || queued(&state) == 0,
    )
    .await;
    assert!(srv.logins().len() >= 2, "reconnected");
    assert!(has_label(&srv, 1, "Work"));
    worker.abort();
}

#[tokio::test]
async fn silent_fetch_reconnects_and_new_mail_and_rows_flow() {
    let srv = fake::Fake::start().await;
    let (state, _tx, rx) = state();
    add(&state, 1001);
    srv.add_message(1, 1, 1001, &["\\Inbox"], RAW);
    srv.add_message(2, 2, 1002, &["\\Inbox"], RAW);
    synced(&state, 1);
    push_label(&state, 1001, 1, "Work");
    srv.silent_on("BODY.PEEK[]");
    let worker = tokio::spawn(run_sync_with(state.clone(), rx, client(&srv), fast()));
    wait_for("new mail after reconnect", Duration::from_secs(10), || {
        stored(&state, 2) && queued(&state) == 0
    })
    .await;
    assert!(srv.logins().len() >= 2, "reconnected");
    assert!(has_label(&srv, 1, "Work"));
    worker.abort();
}

#[tokio::test]
async fn a_request_waiting_on_a_silent_server_gets_imap_offline() {
    let srv = fake::Fake::start().await;
    let (state, tx, rx) = state();
    add(&state, 1001);
    srv.add_message(1, 1, 1001, &["\\Inbox"], RAW);
    synced(&state, 1);
    let worker = tokio::spawn(run_sync_with(state.clone(), rx, client(&srv), fast()));
    wait_for("first IDLE", Duration::from_secs(10), || {
        srv.commands().iter().any(|c| c.contains("IDLE"))
    })
    .await;
    srv.silent_on("BODY.PEEK[]");
    let (ack, got) = oneshot::channel();
    tx.send(ImapCommand::FetchRaw { gm_msgid: 1, ack })
        .await
        .unwrap();
    let res = tokio::time::timeout(Duration::from_secs(5), got)
        .await
        .expect("answered, not hung")
        .expect("ack sent");
    assert_eq!(res, Err(IMAP_OFFLINE.to_string()));
    wait_for("reconnect", Duration::from_secs(10), || {
        srv.logins().len() >= 2
    })
    .await;
    worker.abort();
}

fn backfill(state: &AppState) -> Option<Backfill> {
    state.db.with_conn(|c| read_backfill(c)).unwrap()
}

#[tokio::test]
async fn backfill_marker_is_written_at_start_per_chunk_and_at_the_end() {
    let srv = fake::Fake::start().await;
    let (state, _tx, rx) = state();
    for uid in 1..=60u32 {
        srv.add_message(uid, uid.into(), 5000 + u64::from(uid), &["\\Inbox"], RAW);
    }
    // No sync state: backfill. The second chunk (UIDs 51-60) hangs: marker shows chunk one.
    srv.silent_on("UID FETCH 51:60");
    assert_eq!(backfill(&state), None);
    let worker = tokio::spawn(run_sync_with(state.clone(), rx, client(&srv), fast()));
    wait_for("second chunk asked", Duration::from_secs(10), || {
        srv.commands().iter().any(|c| c.contains("UID FETCH 51:60"))
    })
    .await;
    assert_eq!(
        backfill(&state),
        Some(Backfill {
            done: false,
            stored: 50
        })
    );
    // The reconnect resumes and finishes the backfill.
    wait_for("backfill done", Duration::from_secs(10), || {
        backfill(&state).is_some_and(|b| b.done)
    })
    .await;
    assert_eq!(
        backfill(&state),
        Some(Backfill {
            done: true,
            stored: 60
        })
    );
    assert!(stored(&state, 60));
    worker.abort();
}

#[tokio::test]
async fn delta_start_leaves_an_absent_marker_absent() {
    let srv = fake::Fake::start().await;
    let (state, _tx, rx) = state();
    add(&state, 1001);
    srv.add_message(1, 1, 1001, &["\\Inbox"], RAW);
    srv.add_message(2, 2, 1002, &["\\Inbox"], RAW);
    synced(&state, 1);
    let worker = tokio::spawn(run_sync_with(state.clone(), rx, client(&srv), fast()));
    wait_for("delta", Duration::from_secs(10), || stored(&state, 2)).await;
    assert_eq!(backfill(&state), None, "absent = ready");
    worker.abort();
}

// ---- Acceptance: a frozen server, then a fresh one on the same port --------------------------

/// Freeze the server mid-command (STORE sent, no answer, no FIN, listener closed), start a
/// fresh fake on the same port with one new message: the worker reconnects and the new mail
/// and the queued row land within `limit`. Tracing goes to `log` (when set).
async fn frozen_then_fresh(timing: Timing, limit: Duration, log: Option<std::path::PathBuf>) {
    let _guard = log.map(|path| {
        let file = std::fs::File::create(&path).expect("log file");
        let sub = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_max_level(tracing::Level::INFO)
            .with_writer(std::sync::Mutex::new(file))
            .finish();
        tracing::subscriber::set_default(sub)
    });
    let old = fake::Fake::start().await;
    let port = old.port();
    let (state, _tx, rx) = state();
    add(&state, 1001);
    old.add_message(1, 1, 1001, &["\\Inbox"], RAW);
    synced(&state, 1);
    let worker = tokio::spawn(run_sync_with(
        state.clone(),
        rx,
        ImapClient::plain("127.0.0.1", port, "me@gmail.com"),
        timing,
    ));
    wait_for("first IDLE", Duration::from_secs(10), || {
        old.commands().iter().any(|c| c.contains("IDLE"))
    })
    .await;
    old.silent_on("UID STORE");
    push_label(&state, 1001, 1, "Work");
    state.imap_tx.send(ImapCommand::Wake).await.unwrap();
    wait_for("STORE sent", Duration::from_secs(10), || {
        old.stores().iter().any(|s| s.contains("Work"))
    })
    .await;
    old.freeze().await;
    tracing::info!(
        port,
        "test: old server frozen mid-STORE; fresh server on the same port"
    );
    let fresh = fake::Fake::start_on(port).await;
    fresh.add_message(1, 1, 1001, &["\\Inbox"], RAW);
    fresh.add_message(2, 2, 1002, &["\\Inbox"], RAW);
    let took = wait_for("reconnect + new mail", limit, || {
        stored(&state, 2) && queued(&state) == 0
    })
    .await;
    tracing::info!(
        ?took,
        "test: new mail stored and queued row applied after the freeze"
    );
    assert!(has_label(&fresh, 1, "Work"));
    assert_eq!(fresh.logins().len(), 1);
    worker.abort();
}

#[tokio::test]
async fn frozen_server_then_fresh_server_on_the_same_port() {
    frozen_then_fresh(fast(), Duration::from_secs(10), None).await;
}

/// Same with the production bounds (60 s command timeout): about a minute. Run with
/// `cargo test -p email-server --test imap_timeout -- --ignored`; `WP_E_ACCEPTANCE_LOG`
/// names the log file.
#[tokio::test]
#[ignore = "takes about a minute (production timeouts)"]
async fn acceptance_frozen_server_with_default_timing_within_90_s() {
    let t = Timing::default();
    let log = std::env::var_os("WP_E_ACCEPTANCE_LOG").map(std::path::PathBuf::from);
    frozen_then_fresh(t, Duration::from_secs(90), log).await;
}
