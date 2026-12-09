//! fix WP-2: server drafts mirrored to Gmail Drafts by the worker (APPEND `\Draft`, old copy
//! trashed on a new revision or a discard), against the fake Gmail server.

mod common;
#[path = "imap_queue/fake.rs"]
mod fake;

use std::sync::Arc;
use std::time::Duration;

use email_server::config::Config;
use email_server::db::{Db, gmail_drafts};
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

fn state() -> (AppState, mpsc::Receiver<email_server::imap::ImapCommand>) {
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

fn put(s: &AppState, key: &str, rev: i64) {
    s.db.with_conn(|c| {
        c.execute(
            "INSERT INTO drafts (key, body, fields, updated_at, rev, saved_at)
             VALUES (?1, ?2, ?3, 1, ?4, 1)
             ON CONFLICT(key) DO UPDATE SET body = ?2, rev = ?4, saved_at = 1",
            rusqlite::params![
                key,
                format!("body rev {rev}"),
                r#"{"to":"a@x.example","subject":"Draft subject"}"#,
                rev
            ],
        )?;
        Ok(())
    })
    .unwrap();
}

fn synced(s: &AppState, key: &str) -> Option<(i64, Option<String>)> {
    s.db.with_conn(|c| {
        use rusqlite::OptionalExtension;
        Ok(c.query_row(
            "SELECT synced_rev, message_id FROM gmail_drafts WHERE key = ?1",
            [key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
    })
    .unwrap()
}

fn drafts_in_gmail(srv: &fake::Fake) -> Vec<fake::Msg> {
    srv.messages()
        .into_iter()
        .filter(|m| m.labels.iter().any(|l| l == "\\Draft"))
        .collect()
}

fn has_trash(m: &fake::Msg) -> bool {
    m.labels.iter().any(|l| l == "\\Trash")
}

#[tokio::test]
async fn drafts_are_appended_replaced_and_trashed() {
    let srv = fake::Fake::start().await;
    let (state, rx) = state();
    put(&state, "new", 1);
    let client = ImapClient::plain("127.0.0.1", srv.addr().port(), "me@gmail.com");
    let worker = tokio::spawn(run_sync_with(state.clone(), rx, client, fast()));

    wait_for("first APPEND", || synced(&state, "new").is_some()).await;
    assert_eq!(synced(&state, "new").unwrap().0, 1);
    let first = synced(&state, "new").unwrap().1.unwrap();
    let all = drafts_in_gmail(&srv);
    assert_eq!(all.len(), 1);
    assert!(
        all[0].flags.iter().any(|f| f == "\\Draft") || all[0].labels.iter().any(|l| l == "\\Draft")
    );
    let raw = String::from_utf8_lossy(&all[0].raw).into_owned();
    assert!(
        raw.contains(first.trim_matches(['<', '>'])) && raw.contains("body rev 1"),
        "{raw}"
    );
    assert!(
        raw.contains("Draft subject") && raw.contains("a@x.example"),
        "{raw}"
    );
    assert!(
        srv.commands()
            .iter()
            .any(|c| c.contains("APPEND") && c.contains("Drafts") && c.contains("\\Draft")),
        "{:#?}",
        srv.commands()
    );

    // A new revision: a second APPEND, the old copy goes to the Trash.
    put(&state, "new", 2);
    wait_for("second APPEND", || {
        synced(&state, "new").is_some_and(|s| s.0 == 2)
    })
    .await;
    let second = synced(&state, "new").unwrap().1.unwrap();
    assert_ne!(first, second);
    wait_for("old copy trashed", || {
        drafts_in_gmail(&srv)
            .iter()
            .filter(|m| has_trash(m))
            .count()
            == 1
    })
    .await;
    let live: Vec<_> = drafts_in_gmail(&srv)
        .into_iter()
        .filter(|m| !has_trash(m))
        .collect();
    assert_eq!(live.len(), 1);
    assert!(String::from_utf8_lossy(&live[0].raw).contains("body rev 2"));

    // Discard: the current copy is trashed as well.
    state
        .db
        .with_conn(|c| {
            c.execute("DELETE FROM drafts WHERE key = 'new'", [])?;
            gmail_drafts::forget(c, "new")
        })
        .unwrap();
    wait_for("discarded copy trashed", || {
        drafts_in_gmail(&srv).iter().all(has_trash)
    })
    .await;
    wait_for("trash list empty", || {
        state
            .db
            .with_conn(|c| Ok(gmail_drafts::due(c, i64::MAX, 0)?.is_empty()))
            .unwrap()
    })
    .await;
    worker.abort();
}
