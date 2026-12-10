//! fix WP-2: server drafts mirrored to Gmail Drafts by the worker (APPEND `\Draft`, old copy
//! trashed on a new revision or a discard), against the fake Gmail server.

mod common;
#[path = "imap_queue/fake.rs"]
mod fake;

use std::sync::Arc;
use std::time::Duration;

use email_server::config::Config;
use email_server::db::{Db, drafts, gmail_drafts, outbox_attachments};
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
        draft_quiet: 1,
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

const RAW_PLAIN: &[u8] = b"From: bob@x.example\r\nTo: me@gmail.com\r\nSubject: Hello\r\n\
Message-ID: <orig@x.example>\r\n\r\nhi\r\n";

/// Gmail-written draft (`\Draft` label), optionally a reply to `<orig@x.example>`.
fn gmail_draft(id: &str, reply: bool, subject: &str, body: &str) -> Vec<u8> {
    let refs = if reply {
        "In-Reply-To: <orig@x.example>\r\nReferences: <orig@x.example>\r\n"
    } else {
        ""
    };
    format!(
        "From: me@gmail.com\r\nTo: Bob <bob@x.example>\r\nCc: c@x.example\r\nSubject: {subject}\r\n\
Message-ID: <{id}@mail.gmail.com>\r\n{refs}\r\n{body}\r\n"
    )
    .into_bytes()
}

/// A running worker with one stored thread 77 (message `<orig@x.example>`) and the backfill done.
async fn running(srv: &fake::Fake, timing: Timing) -> (AppState, tokio::task::JoinHandle<()>) {
    let (state, rx) = state();
    srv.add_message(1, 1, 77, &["\\Inbox"], RAW_PLAIN);
    let client = ImapClient::plain("127.0.0.1", srv.addr().port(), "me@gmail.com");
    let worker = tokio::spawn(run_sync_with(state.clone(), rx, client, timing));
    wait_for("first message", || {
        state
            .db
            .with_conn(|c| {
                Ok(c.query_row(
                    "SELECT COUNT(*) FROM messages WHERE gm_thrid = 77",
                    [],
                    |r| r.get::<_, i64>(0),
                )? == 1)
            })
            .unwrap()
    })
    .await;
    (state, worker)
}

fn stored(s: &AppState, key: &str) -> Option<drafts::Draft> {
    s.db.with_conn(|c| drafts::get(c, key)).unwrap()
}

fn appends(srv: &fake::Fake) -> usize {
    srv.commands()
        .iter()
        .filter(|c| c.contains("APPEND") && c.contains("Drafts"))
        .count()
}

#[tokio::test]
async fn gmail_written_drafts_are_imported_and_not_exported_again() {
    let srv = fake::Fake::start().await;
    let (state, worker) = running(&srv, fast()).await;
    srv.add_message(
        2,
        2,
        77,
        &["\\Draft"],
        &gmail_draft("g1", true, "Re: Hello", "My reply"),
    );
    srv.add_message(
        3,
        3,
        500,
        &["\\Draft"],
        &gmail_draft("g2", false, "Fresh", "New text"),
    );
    wait_for("both imported", || {
        stored(&state, "77").is_some() && stored(&state, "new").is_some()
    })
    .await;
    let r = stored(&state, "77").unwrap();
    assert_eq!(r.body, "My reply");
    let f: serde_json::Value = serde_json::from_str(&r.fields).unwrap();
    assert_eq!(f["subject"], "Re: Hello");
    assert_eq!(f["to"], "bob@x.example");
    assert_eq!(f["cc"], "c@x.example");
    assert_eq!(f["mode"], "reply");
    let n = stored(&state, "new").unwrap();
    assert_eq!(n.body, "New text");
    assert_eq!(
        synced(&state, "77"),
        Some((r.rev, Some("<g1@mail.gmail.com>".to_string())))
    );
    // Mirrored already: no copy is written (quiet period is 1 s in this test).
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert_eq!(appends(&srv), 0, "{:#?}", srv.commands());
    // The imported drafts are not mail.
    let msgs: i64 = state
        .db
        .with_conn(|c| Ok(c.query_row("SELECT COUNT(*) FROM messages", [], |r| r.get(0))?))
        .unwrap();
    assert_eq!(msgs, 1);
    worker.abort();
}

#[tokio::test]
async fn gmail_draft_does_not_overwrite_local_edits() {
    let srv = fake::Fake::start().await;
    let (state, worker) = running(&srv, fast()).await;
    // A local draft never mirrored; saved far in the future so it stays quiet.
    state
        .db
        .with_conn(|c| {
            c.execute(
                "INSERT INTO drafts (key, body, fields, updated_at, rev, saved_at)
                 VALUES ('new', 'local text', '{}', 1, 2, 4102444800)",
                [],
            )?;
            Ok(())
        })
        .unwrap();
    srv.add_message(
        2,
        2,
        500,
        &["\\Draft"],
        &gmail_draft("g3", false, "S", "from gmail"),
    );
    // Barrier: a later draft for another key (a thread) is imported after the first was seen.
    srv.add_message(
        3,
        3,
        77,
        &["\\Draft"],
        &gmail_draft("g4", true, "Re", "reply text"),
    );
    wait_for("barrier imported", || stored(&state, "77").is_some()).await;
    assert_eq!(stored(&state, "new").unwrap().body, "local text");
    worker.abort();
}

#[tokio::test]
async fn own_gmail_copy_is_never_imported() {
    let srv = fake::Fake::start().await;
    let (state, worker) = running(&srv, fast()).await;
    put(&state, "55", 1);
    wait_for("APPEND", || synced(&state, "55").is_some()).await;
    // The copy shows up in All Mail on a later refresh; it must not come back as a draft.
    tokio::time::sleep(Duration::from_millis(2000)).await;
    let keys: Vec<String> = state
        .db
        .with_conn(|c| {
            let mut st = c.prepare("SELECT key FROM drafts")?;
            Ok(st.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?)
        })
        .unwrap();
    assert_eq!(keys, ["55"]);
    assert_eq!(appends(&srv), 1);
    let raw = String::from_utf8_lossy(&drafts_in_gmail(&srv)[0].raw).into_owned();
    assert!(raw.starts_with("X-Kaihuman-Draft: 55"), "{raw}");
    worker.abort();
}

fn put_with_file(s: &AppState, key: &str, name: &str, data: &[u8]) {
    s.db.with_conn(|c| {
        let m = outbox_attachments::insert_pending(c, name, "text/plain", data, 100)?;
        let d = drafts::Draft {
            key: key.into(),
            body: "see file".into(),
            fields: format!(r#"{{"to":"a@x.example","atts":"{}"}}"#, m.id),
            updated_at: 1,
            rev: 0,
        };
        drafts::put(c, &d, None, std::slice::from_ref(&m.id), 1)?;
        Ok(())
    })
    .unwrap();
}

#[tokio::test]
async fn gmail_copy_carries_files_and_leaves_out_oversize_ones() {
    let srv = fake::Fake::start().await;
    let (state, worker) = running(&srv, fast()).await;
    put_with_file(&state, "11", "report.txt", b"FILEDATA");
    wait_for("APPEND with file", || synced(&state, "11").is_some()).await;
    let raw = String::from_utf8_lossy(&drafts_in_gmail(&srv)[0].raw).into_owned();
    assert!(raw.contains("multipart/mixed"), "{raw}");
    assert!(
        raw.contains("report.txt") && raw.contains("see file"),
        "{raw}"
    );

    put_with_file(&state, "12", "huge.bin", &vec![0u8; 26 * 1024 * 1024]);
    wait_for("APPEND without file", || synced(&state, "12").is_some()).await;
    let raw = drafts_in_gmail(&srv)
        .iter()
        .map(|m| String::from_utf8_lossy(&m.raw).into_owned())
        .find(|r| r.starts_with("X-Kaihuman-Draft: 12"))
        .unwrap();
    assert!(
        raw.contains("see file") && !raw.contains("huge.bin"),
        "{raw}"
    );
    worker.abort();
}

#[tokio::test]
async fn emptied_draft_is_removed_from_gmail() {
    let srv = fake::Fake::start().await;
    let (state, worker) = running(&srv, fast()).await;
    put(&state, "new", 1);
    wait_for("APPEND", || synced(&state, "new").is_some()).await;
    state
        .db
        .with_conn(|c| {
            c.execute(
                "UPDATE drafts SET body = '', fields = '{}', rev = 2, saved_at = 1 WHERE key = 'new'",
                [],
            )?;
            Ok(())
        })
        .unwrap();
    wait_for("copy trashed", || {
        let d = drafts_in_gmail(&srv);
        !d.is_empty() && d.iter().all(has_trash)
    })
    .await;
    assert_eq!(appends(&srv), 1);
    assert_eq!(synced(&state, "new").unwrap().0, 2);
    assert!(stored(&state, "new").is_some());
    worker.abort();
}

#[tokio::test]
async fn a_draft_put_wakes_an_idling_worker() {
    use axum::body::Body;
    use axum::http::{Request, header};
    use tower::ServiceExt;

    let srv = fake::Fake::start().await;
    // IDLE lasts a minute: only the Wake from the route can bring the APPEND in time.
    let timing = Timing {
        idle: Duration::from_secs(60),
        done: Duration::from_secs(2),
        ..fast()
    };
    let (state, worker) = running(&srv, timing).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let app = common::router(state.clone());
    let req = Request::put("/drafts/new")
        .header(header::COOKIE, common::cookie())
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"body":"typed","fields":{"to":"a@x.example"},"updated_at":1}"#,
        ))
        .unwrap();
    let res = app.oneshot(req).await.unwrap();
    assert!(res.status().is_success(), "{}", res.status());
    let end = tokio::time::Instant::now() + Duration::from_secs(8);
    while synced(&state, "new").is_none() {
        assert!(tokio::time::Instant::now() < end, "no APPEND after the PUT");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(appends(&srv), 1);
    worker.abort();
}

#[tokio::test]
async fn a_resave_in_gmail_with_the_same_message_id_is_imported_again() {
    let srv = fake::Fake::start().await;
    let (state, worker) = running(&srv, fast()).await;
    srv.add_message(2, 2, 77, &["\\Draft"], &gmail_draft("g1", true, "Re", "v1"));
    wait_for("first import", || stored(&state, "77").is_some()).await;
    // Gmail keeps the Message-ID when the draft is saved again (new UID and X-GM-MSGID).
    srv.add_message(3, 3, 77, &["\\Draft"], &gmail_draft("g1", true, "Re", "v2"));
    wait_for("second import", || {
        stored(&state, "77").is_some_and(|d| d.body == "v2")
    })
    .await;
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert_eq!(appends(&srv), 0);
    let trash: i64 = state
        .db
        .with_conn(
            |c| Ok(c.query_row("SELECT COUNT(*) FROM gmail_drafts_trash", [], |r| r.get(0))?),
        )
        .unwrap();
    assert_eq!(trash, 0);
    worker.abort();
}

#[tokio::test]
async fn a_second_new_gmail_draft_does_not_replace_the_first() {
    let srv = fake::Fake::start().await;
    let (state, worker) = running(&srv, fast()).await;
    srv.add_message(
        2,
        2,
        500,
        &["\\Draft"],
        &gmail_draft("g2", false, "A", "first"),
    );
    wait_for("first import", || stored(&state, "new").is_some()).await;
    srv.add_message(
        3,
        3,
        501,
        &["\\Draft"],
        &gmail_draft("g5", false, "B", "second"),
    );
    // Barrier: a later draft for a thread is imported after the second was seen.
    srv.add_message(
        4,
        4,
        77,
        &["\\Draft"],
        &gmail_draft("g6", true, "Re", "barrier"),
    );
    wait_for("barrier", || stored(&state, "77").is_some()).await;
    assert_eq!(stored(&state, "new").unwrap().body, "first");
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert!(
        srv.messages().iter().all(|m| !has_trash(m)),
        "nothing is trashed in Gmail"
    );
    worker.abort();
}

fn keys(s: &AppState) -> Vec<String> {
    s.db.with_conn(|c| {
        let mut st = c.prepare("SELECT key FROM drafts ORDER BY key")?;
        Ok(st.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?)
    })
    .unwrap()
}

#[tokio::test]
async fn drafts_that_existed_before_the_first_sync_are_imported_once() {
    let srv = fake::Fake::start().await;
    let (state, rx) = state();
    srv.add_message(1, 1, 77, &["\\Inbox"], RAW_PLAIN);
    srv.add_message(
        2,
        2,
        77,
        &["\\Draft"],
        &gmail_draft("o1", true, "Re", "old reply"),
    );
    srv.add_message(
        3,
        3,
        500,
        &["\\Draft"],
        &gmail_draft("o2", false, "Old", "old new"),
    );
    let client = ImapClient::plain("127.0.0.1", srv.addr().port(), "me@gmail.com");
    let worker = tokio::spawn(run_sync_with(state.clone(), rx, client, fast()));
    let marker = || -> Option<String> {
        state
            .db
            .with_conn(|c| {
                use rusqlite::OptionalExtension;
                Ok(c.query_row(
                    "SELECT value FROM app_kv WHERE key = 'drafts_scan_v1'",
                    [],
                    |r| r.get(0),
                )
                .optional()?)
            })
            .unwrap()
    };
    // The scan stores the drafts first and writes its marker after the last one.
    wait_for("both imported and the scan marked", || {
        stored(&state, "77").is_some() && stored(&state, "new").is_some() && marker().is_some()
    })
    .await;
    assert_eq!(stored(&state, "77").unwrap().body, "old reply");
    // Once only: a draft discarded here is not fetched again by a later connection.
    state
        .db
        .with_conn(|c| {
            drafts::delete(c, "77")?;
            Ok(())
        })
        .unwrap();
    srv.drop_all();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(stored(&state, "77").is_none());
    worker.abort();
}

fn gmail_draft_with_file(id: &str, name: &str, data: &str) -> Vec<u8> {
    format!(
        "From: me@gmail.com\r\nTo: bob@x.example\r\nSubject: With file\r\n\
Message-ID: <{id}@mail.gmail.com>\r\nMIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"B\"\r\n\r\n--B\r\nContent-Type: text/plain\r\n\r\nsee file\r\n\
--B\r\nContent-Type: text/plain; name=\"{name}\"\r\nContent-Disposition: attachment; filename=\"{name}\"\r\n\r\n{data}\r\n--B--\r\n"
    )
    .into_bytes()
}

fn held(s: &AppState, key: &str) -> Vec<(String, i64)> {
    s.db.with_conn(|c| {
        let mut st = c.prepare(
            "SELECT filename, size FROM outbox_attachments
             WHERE draft_key = ?1 AND outbox_id IS NULL ORDER BY filename",
        )?;
        Ok(st
            .query_map([key], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?)
    })
    .unwrap()
}

#[tokio::test]
async fn files_of_a_gmail_draft_are_held_and_replaced_on_a_resave() {
    let srv = fake::Fake::start().await;
    let (state, worker) = running(&srv, fast()).await;
    srv.add_message(
        2,
        2,
        500,
        &["\\Draft"],
        &gmail_draft_with_file("f1", "a.txt", "AAAA"),
    );
    wait_for("import", || stored(&state, "new").is_some()).await;
    assert_eq!(held(&state, "new"), [("a.txt".to_string(), 4)]);
    let d = stored(&state, "new").unwrap();
    let f: serde_json::Value = serde_json::from_str(&d.fields).unwrap();
    assert_eq!(drafts::att_ids(&f).len(), 1);
    // Re-saved in Gmail with another file: the old one is gone.
    srv.add_message(
        3,
        3,
        500,
        &["\\Draft"],
        &gmail_draft_with_file("f1", "b.txt", "BBBBBB"),
    );
    wait_for("second file", || {
        held(&state, "new") == [("b.txt".to_string(), 6)]
    })
    .await;
    let n: i64 = state
        .db
        .with_conn(
            |c| Ok(c.query_row("SELECT COUNT(*) FROM outbox_attachments", [], |r| r.get(0))?),
        )
        .unwrap();
    assert_eq!(n, 1, "the replaced file is deleted, not orphaned");
    // Not mirrored back (it is Gmail's own copy).
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert_eq!(appends(&srv), 0);
    worker.abort();
}

#[tokio::test]
async fn a_busy_new_slot_sends_further_gmail_drafts_to_their_own_keys() {
    let srv = fake::Fake::start().await;
    let (state, worker) = running(&srv, fast()).await;
    srv.add_message(
        2,
        2,
        500,
        &["\\Draft"],
        &gmail_draft("n1", false, "A", "first"),
    );
    wait_for("first", || stored(&state, "new").is_some()).await;
    srv.add_message(
        3,
        3,
        501,
        &["\\Draft"],
        &gmail_draft("n2", false, "B", "second"),
    );
    wait_for("second", || stored(&state, "new:3").is_some()).await;
    assert_eq!(stored(&state, "new").unwrap().body, "first");
    assert_eq!(stored(&state, "new:3").unwrap().body, "second");
    // A re-save of the second one stays in its key.
    srv.add_message(
        4,
        4,
        501,
        &["\\Draft"],
        &gmail_draft("n2", false, "B", "second v2"),
    );
    wait_for("resave", || {
        stored(&state, "new:3").is_some_and(|d| d.body == "second v2")
    })
    .await;
    assert_eq!(keys(&state), ["new", "new:3"]);
    worker.abort();
}

#[tokio::test]
async fn import_and_vanish_send_draft_changed_events() {
    let srv = fake::Fake::start().await;
    let (state, worker) = running(&srv, fast()).await;
    let mut rx = state.ui_tx.subscribe();
    srv.add_message(2, 2, 77, &["\\Draft"], &gmail_draft("e1", true, "Re", "x"));
    wait_for("import", || stored(&state, "77").is_some()).await;
    let ev = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(email_server::web::UiEvent::DraftChanged { key, kind }) = rx.recv().await {
                return (key, kind);
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(ev, ("77".to_string(), "imported".to_string()));
    let e = email_server::web::UiEvent::DraftChanged {
        key: "77".into(),
        kind: "dropped".into(),
    };
    assert_eq!(e.name(), "draft-changed");
    assert_eq!(
        serde_json::to_value(&e).unwrap()["kind"],
        serde_json::json!("dropped")
    );
    worker.abort();
}

fn check_timing() -> Timing {
    Timing {
        draft_check: 1,
        ..fast()
    }
}

#[tokio::test]
async fn a_mirrored_copy_gone_from_gmail_drops_unchanged_drafts_and_reexports_edited_ones() {
    let srv = fake::Fake::start().await;
    let (state, worker) = running(&srv, check_timing()).await;
    let mut rx = state.ui_tx.subscribe();
    put(&state, "55", 1);
    put(&state, "56", 1);
    wait_for("both mirrored", || {
        synced(&state, "55").is_some() && synced(&state, "56").is_some()
    })
    .await;
    let first56 = synced(&state, "56").unwrap().1.unwrap();
    // Old enough to be looked for; 56 edited here (held back by a far-future save time).
    state
        .db
        .with_conn(|c| {
            c.execute("UPDATE gmail_drafts SET appended_at = 0", [])?;
            c.execute(
                "UPDATE drafts SET rev = 2, body = 'edited', saved_at = 4102444800
                 WHERE key = '56'",
                [],
            )?;
            Ok(())
        })
        .unwrap();
    for m in drafts_in_gmail(&srv) {
        srv.remove_message(m.uid);
    }
    wait_for("55 dropped", || stored(&state, "55").is_none()).await;
    wait_for("56 forgotten", || {
        synced(&state, "56").is_some_and(|s| s.1.is_none())
    })
    .await;
    assert_eq!(stored(&state, "56").unwrap().body, "edited");
    let ev = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(email_server::web::UiEvent::DraftChanged { key, kind }) = rx.recv().await {
                return (key, kind);
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(ev, ("55".to_string(), "dropped".to_string()));
    // Released for export: a new copy with the edit is appended.
    state
        .db
        .with_conn(|c| {
            c.execute("UPDATE drafts SET saved_at = 1 WHERE key = '56'", [])?;
            Ok(())
        })
        .unwrap();
    wait_for("56 exported again", || {
        synced(&state, "56").is_some_and(|s| s.0 == 2 && s.1.as_deref() != Some(&first56))
    })
    .await;
    let raw = drafts_in_gmail(&srv)
        .iter()
        .map(|m| String::from_utf8_lossy(&m.raw).into_owned())
        .find(|r| r.starts_with("X-Kaihuman-Draft: 56"))
        .unwrap();
    assert!(raw.contains("edited"));
    worker.abort();
}

#[tokio::test]
async fn a_refused_drafts_scan_does_not_block_sync_and_is_retried() {
    let srv = fake::Fake::start().await;
    srv.reject_fetch_matching(Some("2".into()));
    let (state, rx) = state();
    srv.add_message(1, 1, 77, &["\\Inbox"], RAW_PLAIN);
    srv.add_message(
        2,
        2,
        77,
        &["\\Draft"],
        &gmail_draft("o1", true, "Re", "old reply"),
    );
    let client = ImapClient::plain("127.0.0.1", srv.addr().port(), "me@gmail.com");
    let worker = tokio::spawn(run_sync_with(state.clone(), rx, client, fast()));
    wait_for("first message", || {
        state
            .db
            .with_conn(|c| {
                Ok(c.query_row("SELECT COUNT(*) FROM messages", [], |r| r.get::<_, i64>(0))? == 1)
            })
            .unwrap()
    })
    .await;
    // Sync goes on: a new mail arrives although the scan was refused.
    srv.add_message(3, 3, 78, &["\\Inbox"], RAW_PLAIN);
    srv.push_exists();
    wait_for("later mail synced", || {
        state
            .db
            .with_conn(|c| {
                Ok(c.query_row(
                    "SELECT COUNT(*) FROM messages WHERE gm_thrid = 78",
                    [],
                    |r| r.get::<_, i64>(0),
                )? == 1)
            })
            .unwrap()
    })
    .await;
    assert!(stored(&state, "77").is_none());
    // The next connection scans again, and the marker is set only once it worked.
    srv.reject_fetch_matching(None);
    srv.drop_all();
    wait_for("draft imported on retry", || stored(&state, "77").is_some()).await;
    worker.abort();
}

fn scan_marker(s: &AppState) -> Option<String> {
    s.db.with_conn(|c| {
        use rusqlite::OptionalExtension;
        Ok(c.query_row(
            "SELECT value FROM app_kv WHERE key = 'drafts_scan_v1'",
            [],
            |r| r.get(0),
        )
        .optional()?)
    })
    .unwrap()
}

#[tokio::test]
async fn a_refused_search_draft_leaves_the_scan_marker_unset() {
    let srv = fake::Fake::start().await;
    srv.reject_search_matching(Some("DRAFT".into()));
    let (state, rx) = state();
    srv.add_message(1, 1, 77, &["\\Inbox"], RAW_PLAIN);
    srv.add_message(
        2,
        2,
        77,
        &["\\Draft"],
        &gmail_draft("o1", true, "Re", "old reply"),
    );
    let client = ImapClient::plain("127.0.0.1", srv.addr().port(), "me@gmail.com");
    let worker = tokio::spawn(run_sync_with(state.clone(), rx, client, fast()));
    wait_for("scan attempt counted", || {
        state
            .db
            .with_conn(|c| {
                Ok(c.query_row(
                    "SELECT COUNT(*) FROM app_kv WHERE key = 'drafts_scan_tries'",
                    [],
                    |r| r.get::<_, i64>(0),
                )? == 1)
            })
            .unwrap()
    })
    .await;
    // A NO is not "no drafts": the marker stays unset, the next connection scans again.
    assert!(scan_marker(&state).is_none());
    assert!(stored(&state, "77").is_none());
    srv.reject_search_matching(None);
    srv.drop_all();
    wait_for("draft imported on retry", || stored(&state, "77").is_some()).await;
    wait_for("marker set", || scan_marker(&state).is_some()).await;
    worker.abort();
}

#[tokio::test]
async fn the_drafts_scan_imports_more_than_one_hundred_drafts() {
    let srv = fake::Fake::start().await;
    let (state, rx) = state();
    srv.add_message(1, 1, 77, &["\\Inbox"], RAW_PLAIN);
    for i in 0..130u32 {
        srv.add_message(
            10 + i,
            u64::from(10 + i),
            1000 + u64::from(i),
            &["\\Draft"],
            &gmail_draft(&format!("n{i}"), false, "New", &format!("body {i}")),
        );
    }
    let client = ImapClient::plain("127.0.0.1", srv.addr().port(), "me@gmail.com");
    let worker = tokio::spawn(run_sync_with(state.clone(), rx, client, fast()));
    wait_for("marker set", || scan_marker(&state).is_some()).await;
    let n: i64 = state
        .db
        .with_conn(|c| Ok(c.query_row("SELECT COUNT(*) FROM drafts", [], |r| r.get(0))?))
        .unwrap();
    assert_eq!(n, 130);
    worker.abort();
}

#[tokio::test]
async fn a_refused_vanished_check_keeps_the_local_draft() {
    let srv = fake::Fake::start().await;
    let (state, worker) = running(&srv, check_timing()).await;
    put(&state, "55", 1);
    wait_for("mirrored", || {
        synced(&state, "55").is_some_and(|s| s.1.is_some())
    })
    .await;
    let id = synced(&state, "55").unwrap().1.unwrap();
    let q = email_server::imap::sync::draft_alive_query(&id).unwrap();
    srv.reject_search_matching(Some(q));
    state
        .db
        .with_conn(|c| {
            c.execute("UPDATE gmail_drafts SET appended_at = 0", [])?;
            Ok(())
        })
        .unwrap();
    for m in drafts_in_gmail(&srv) {
        srv.remove_message(m.uid);
    }
    // A NO is not "gone": several checks (every 1 s) leave the draft alone.
    tokio::time::sleep(Duration::from_millis(3500)).await;
    assert!(stored(&state, "55").is_some());
    // Once the search answers, the same check drops it (so the check did run).
    srv.reject_search_matching(None);
    wait_for("55 dropped", || stored(&state, "55").is_none()).await;
    worker.abort();
}
