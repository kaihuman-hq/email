//! Projects (docs/plans/projects-plan.md, sections 2, 3, 7): Gmail label jobs (CREATE, RENAME,
//! merge, DELETE) run by the sync worker against the fake Gmail server, the echo guard, the
//! sent-copy ingest hook and the `project:` search operator.

mod common;
#[path = "imap_queue/fake.rs"]
mod fake;

use std::sync::Arc;
use std::time::Duration;

use email_server::config::Config;
use email_server::db::search::search;
use email_server::db::search_query::parse;
use email_server::db::threads::{self, NewMessage, SyncState, upsert_message};
use email_server::db::{Container, Db, imap_jobs, imap_queue, projects, workflow as wf};
use email_server::imap::ImapCommand;
use email_server::imap::client::{FetchedMessage, ImapClient};
use email_server::imap::sync::{Timing, apply_flag_changes, run_sync_with};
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

fn state() -> (AppState, mpsc::Receiver<ImapCommand>) {
    let cfg = Arc::new(Config::from_toml_str(CFG).unwrap());
    let (ui_tx, _) = broadcast::channel(16);
    let (imap_tx, rx) = mpsc::channel(64);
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
        idle: Duration::from_millis(400),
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

fn start(
    srv: &fake::Fake,
    s: &AppState,
    rx: mpsc::Receiver<ImapCommand>,
) -> tokio::task::JoinHandle<()> {
    let client = ImapClient::plain("127.0.0.1", srv.addr().port(), "me@gmail.com");
    tokio::spawn(run_sync_with(s.clone(), rx, client, fast()))
}

/// Local state as if the mailbox was synced up to `last_uid` (no backfill on connect).
fn synced(s: &AppState, last_uid: u32) {
    s.db.with_conn(|c| {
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

fn raw(msgid: &str, from: &str, to: &str) -> Vec<u8> {
    format!(
        "From: {from}\r\nTo: {to}\r\nSubject: s\r\nMessage-ID: {msgid}\r\nDate: Tue, 1 Dec 2026 10:00:00 +0000\r\n\r\nhi\r\n"
    )
    .into_bytes()
}

/// Thread `thrid` with one stored message (uid = msgid = `id`) carrying `labels`.
fn add_local(s: &AppState, id: i64, thrid: i64, labels: &[&str]) {
    s.db.with_conn(|c| {
        let m = NewMessage {
            gm_msgid: id,
            gm_thrid: thrid,
            imap_uid: id as u32,
            message_id_header: format!("<m{id}@x>"),
            from_addr: "x@a.example".into(),
            subject: format!("s{id}"),
            body_text: "hi".into(),
            labels: labels.iter().map(|l| l.to_string()).collect(),
            received_at: 1_700_000_000 + id,
            ..Default::default()
        };
        upsert_message(c, &m, Container::Feed)?;
        wf::refresh_thread_labels(c, thrid)
    })
    .unwrap();
}

fn jobs(s: &AppState) -> i64 {
    s.db.with_conn(|c| imap_jobs::count(c)).unwrap()
}

fn project_names(s: &AppState) -> Vec<String> {
    s.db.with_conn(|c| projects::names(c)).unwrap()
}

fn thread_projects(s: &AppState, thrid: i64) -> Vec<String> {
    s.db.with_conn(|c| projects::thread_projects(c, thrid))
        .unwrap()
}

fn pos(cmds: &[String], needle: &str) -> Option<usize> {
    cmds.iter().position(|c| c.contains(needle))
}

fn has_label(srv: &fake::Fake, uid: u32, label: &str) -> bool {
    srv.message(uid)
        .is_some_and(|m| m.labels.iter().any(|l| l == label))
}

#[tokio::test]
async fn create_runs_create_in_gmail() {
    let srv = fake::Fake::start().await;
    let (s, rx) = state();
    synced(&s, 0);
    s.db.with_conn(|c| {
        projects::create(c, "Acme", 1).unwrap();
        Ok(())
    })
    .unwrap();
    assert_eq!(jobs(&s), 1);
    let w = start(&srv, &s, rx);
    wait_for("job done", || jobs(&s) == 0).await;
    assert!(
        srv.created_labels().contains(&"Projects/Acme".to_string()),
        "{:?}",
        srv.commands()
    );
    assert_eq!(project_names(&s), vec!["Acme"]);
    w.abort();
}

#[tokio::test]
async fn rename_runs_rename_and_relabels_mail() {
    let srv = fake::Fake::start().await;
    srv.add_message(
        1,
        1,
        1001,
        &["\\Inbox", "Projects/Acme"],
        &raw("<m1@x>", "x@a.example", "me@gmail.com"),
    );
    let (s, rx) = state();
    add_local(&s, 1, 1001, &["Projects/Acme"]);
    s.db.with_conn(|c| {
        wf::add_gmail_label(c, "Projects/Acme")?;
        projects::rename(c, "Acme", "Beta", 1).unwrap();
        Ok(())
    })
    .unwrap();
    synced(&s, 1);
    let w = start(&srv, &s, rx);
    wait_for("job done", || jobs(&s) == 0).await;
    let cmds = srv.commands();
    assert!(
        pos(&cmds, "RENAME \"Projects/Acme\" \"Projects/Beta\"").is_some(),
        "{cmds:?}"
    );
    assert!(has_label(&srv, 1, "Projects/Beta"));
    assert!(!has_label(&srv, 1, "Projects/Acme"));
    // The flag refresh after the rename does not bring the old name back.
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(thread_projects(&s, 1001), vec!["Beta"]);
    assert_eq!(project_names(&s), vec!["Beta"]);
    w.abort();
}

#[tokio::test]
async fn rename_to_an_existing_label_merges_then_deletes() {
    let srv = fake::Fake::start().await;
    let r = |id: &str| raw(id, "x@a.example", "me@gmail.com");
    srv.add_message(1, 1, 1001, &["\\Inbox", "Projects/Acme"], &r("<m1@x>"));
    srv.add_message(2, 2, 1002, &["\\Inbox", "Projects/Beta"], &r("<m2@x>"));
    let (s, rx) = state();
    add_local(&s, 1, 1001, &["Projects/Acme"]);
    s.db.with_conn(|c| {
        wf::add_gmail_label(c, "Projects/Acme")?;
        // Gmail knows `Beta` already; this client does not (made in Gmail meanwhile).
        projects::rename(c, "Acme", "Beta", 1).unwrap();
        Ok(())
    })
    .unwrap();
    synced(&s, 2);
    let w = start(&srv, &s, rx);
    wait_for("job done", || jobs(&s) == 0).await;
    let cmds = srv.commands();
    let (ren, del) = (
        pos(&cmds, "RENAME").expect("RENAME"),
        pos(&cmds, "DELETE \"Projects/Acme\"").expect("DELETE"),
    );
    let store = pos(&cmds, "UID STORE").expect("STORE");
    assert!(ren < store && store < del, "{cmds:?}");
    assert!(srv.stores().iter().any(|l| l.contains("Projects/Beta")));
    assert!(has_label(&srv, 1, "Projects/Beta"));
    assert!(has_label(&srv, 2, "Projects/Beta"));
    assert!(!has_label(&srv, 1, "Projects/Acme"));
    w.abort();
}

#[tokio::test]
async fn delete_runs_delete_and_keeps_the_mail() {
    let srv = fake::Fake::start().await;
    srv.add_message(
        1,
        1,
        1001,
        &["\\Inbox", "Projects/Acme"],
        &raw("<m1@x>", "x@a.example", "me@gmail.com"),
    );
    let (s, rx) = state();
    add_local(&s, 1, 1001, &["Projects/Acme"]);
    s.db.with_conn(|c| {
        wf::add_gmail_label(c, "Projects/Acme")?;
        assert_eq!(projects::delete(c, "Acme", 1).unwrap(), 1);
        Ok(())
    })
    .unwrap();
    synced(&s, 1);
    let w = start(&srv, &s, rx);
    wait_for("job done", || jobs(&s) == 0).await;
    assert!(pos(&srv.commands(), "DELETE \"Projects/Acme\"").is_some());
    assert!(!has_label(&srv, 1, "Projects/Acme"));
    assert!(srv.message(1).is_some(), "mail stays");
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(
        thread_projects(&s, 1001).is_empty(),
        "no echo brings it back"
    );
    assert!(project_names(&s).is_empty());
    w.abort();
}

#[tokio::test]
async fn jobs_left_in_the_table_run_after_a_restart() {
    let srv = fake::Fake::start().await;
    srv.create_label("Projects/Old");
    let (s, rx) = state();
    synced(&s, 0);
    s.db.with_conn(|c| {
        projects::create(c, "Acme", 1).unwrap();
        wf::add_gmail_label(c, "Projects/Old")?;
        projects::rename(c, "Old", "Newer", 1).unwrap();
        Ok(())
    })
    .unwrap();
    assert_eq!(jobs(&s), 2);
    // First process: Gmail is unreachable (nothing listens on the port).
    let dead = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let w1 = tokio::spawn(run_sync_with(
        s.clone(),
        rx,
        ImapClient::plain("127.0.0.1", dead, "me@gmail.com"),
        fast(),
    ));
    tokio::time::sleep(Duration::from_millis(400)).await;
    w1.abort();
    let _ = w1.await;
    assert_eq!(jobs(&s), 2, "rows kept while offline");
    // Restart: a new worker (fresh channel) runs them in id order.
    let (tx, rx2) = mpsc::channel(8);
    let mut s2 = s.clone();
    s2.imap_tx = tx;
    let w2 = start(&srv, &s2, rx2);
    wait_for("jobs done", || jobs(&s) == 0).await;
    let created = srv.created_labels();
    assert!(
        created.contains(&"Projects/Acme".to_string()),
        "{created:?}"
    );
    assert!(
        created.contains(&"Projects/Newer".to_string()),
        "{created:?}"
    );
    assert!(
        !created.contains(&"Projects/Old".to_string()),
        "{created:?}"
    );
    w2.abort();
}

#[tokio::test]
async fn label_job_runs_before_a_queued_store_naming_the_label() {
    let srv = fake::Fake::start().await;
    srv.add_message(
        1,
        1,
        1001,
        &["\\Inbox"],
        &raw("<m1@x>", "x@a.example", "me@gmail.com"),
    );
    let (s, rx) = state();
    add_local(&s, 1, 1001, &[]);
    s.db.with_conn(|c| {
        projects::create(c, "Acme", 1).unwrap();
        assert!(projects::set_thread(c, 1001, "Acme", true, 1)?);
        Ok(())
    })
    .unwrap();
    synced(&s, 1);
    let w = start(&srv, &s, rx);
    wait_for("both done", || {
        jobs(&s) == 0 && s.db.with_conn(|c| imap_queue::count(c)).unwrap() == 0
    })
    .await;
    let cmds = srv.commands();
    let (create, store) = (
        pos(&cmds, "CREATE \"Projects/Acme\"").expect("CREATE"),
        cmds.iter()
            .position(|c| c.starts_with("UID STORE") && c.contains("Projects/Acme"))
            .expect("STORE"),
    );
    assert!(create < store, "{cmds:?}");
    assert!(has_label(&srv, 1, "Projects/Acme"));
    w.abort();
}

#[tokio::test]
async fn list_echo_during_a_pending_job_keeps_the_local_view() {
    let srv = fake::Fake::start().await;
    srv.create_label("Projects/Acme");
    srv.reject_label_commands(true);
    let (s, rx) = state();
    synced(&s, 0);
    s.db.with_conn(|c| {
        wf::add_gmail_label(c, "Projects/Acme")?;
        projects::rename(c, "Acme", "Beta", 1).unwrap();
        Ok(())
    })
    .unwrap();
    let w = start(&srv, &s, rx);
    wait_for("RENAME tried", || pos(&srv.commands(), "RENAME").is_some()).await;
    // LIST at connect reported only the old name; the local view stays.
    assert_eq!(project_names(&s), vec!["Beta"]);
    assert_eq!(jobs(&s), 1, "refused: row kept");
    // Gmail accepts later; a wake retries.
    srv.reject_label_commands(false);
    s.imap_tx.send(ImapCommand::Wake).await.unwrap();
    wait_for("job done", || jobs(&s) == 0).await;
    assert!(srv.created_labels().contains(&"Projects/Beta".to_string()));
    w.abort();
}

fn fetched(uid: u32, msgid: u64, thrid: u64, labels: &[&str]) -> FetchedMessage {
    FetchedMessage {
        uid,
        gm_msgid: msgid,
        gm_thrid: thrid,
        labels: labels.iter().map(|s| s.to_string()).collect(),
        flags: vec![],
        internal_date: Some(1000),
        modseq: None,
        raw: None,
        size: None,
    }
}

#[test]
fn flag_changes_with_a_stale_old_label_keep_the_renamed_one() {
    let db = Db::open_in_memory().unwrap();
    db.with_conn(|c| {
        let m = NewMessage {
            gm_msgid: 1,
            gm_thrid: 100,
            imap_uid: 1,
            message_id_header: "<m1@x>".into(),
            from_addr: "x@a.example".into(),
            labels: vec!["Projects/Acme".into(), "\\Inbox".into()],
            received_at: 10,
            ..Default::default()
        };
        upsert_message(c, &m, Container::Feed)?;
        wf::refresh_thread_labels(c, 100)?;
        wf::add_gmail_label(c, "Projects/Acme")?;
        projects::rename(c, "Acme", "Beta", 2).unwrap();
        assert_eq!(projects::thread_projects(c, 100)?, vec!["Beta"]);
        // Gmail's answer predates the RENAME and still says `Acme` (+ a new system label).
        let stale = fetched(1, 1, 100, &["Projects/Acme", "\\Inbox", "\\Important"]);
        apply_flag_changes(c, &[stale], &Default::default())?;
        assert_eq!(projects::thread_projects(c, 100)?, vec!["Beta"]);
        assert!(wf::thread_labels(c, 100)?.contains(&"Projects/Beta".to_string()));
        // Once the job is gone the name is plain again.
        imap_jobs::remove(c, "label:rename:projects/acme")?;
        let late = fetched(1, 1, 100, &["Projects/Acme"]);
        apply_flag_changes(c, &[late], &Default::default())?;
        assert_eq!(projects::thread_projects(c, 100)?, vec!["Acme"]);
        Ok(())
    })
    .unwrap();
}

async fn sent_copy_is_labeled(backfill: bool) {
    let srv = fake::Fake::start().await;
    // The sent copy (Gmail filed it in Sent Mail itself, or our APPEND did: same Message-ID).
    srv.add_message(
        1,
        1,
        1001,
        &["\\Sent"],
        &raw("<sent1@x>", "me@gmail.com", "a@x.example"),
    );
    let (s, rx) = state();
    if !backfill {
        synced(&s, 0);
    }
    s.db.with_conn(|c| {
        projects::create(c, "Acme", 1).unwrap();
        projects::add_pending(c, "<sent1@x>", "o1", "Projects/Acme", 1)?;
        projects::add_pending(c, "<other@x>", "o2", "Projects/Acme", 1)
    })
    .unwrap();
    let w = start(&srv, &s, rx);
    wait_for("thread labeled", || {
        thread_projects(&s, 1001) == vec!["Acme".to_string()]
    })
    .await;
    // The STORE goes to Gmail (after the CREATE job).
    wait_for("STORE ran", || has_label(&srv, 1, "Projects/Acme")).await;
    let left: i64 = s
        .db
        .with_conn(|c| Ok(c.query_row("SELECT COUNT(*) FROM project_pending", [], |r| r.get(0))?))
        .unwrap();
    assert_eq!(left, 1, "only the row of the unseen mail is left");
    w.abort();
}

#[tokio::test]
async fn ingest_of_a_sent_copy_labels_the_thread_live() {
    sent_copy_is_labeled(false).await;
}

#[tokio::test]
async fn ingest_of_a_sent_copy_labels_the_thread_in_backfill() {
    sent_copy_is_labeled(true).await;
}

#[test]
fn project_search_matches_names_ignoring_case_and_dashes() {
    let db = Db::open_in_memory().unwrap();
    db.with_conn(|c| {
        for (id, thr, labels) in [
            (1, 1, vec!["Projects/Big Deal"]),
            (2, 2, vec!["Projects/Acme"]),
            (3, 3, vec!["Work"]),
            (4, 4, vec!["Projects/Acme", "Projects/Big Deal"]),
        ] {
            let m = NewMessage {
                gm_msgid: id,
                gm_thrid: thr,
                imap_uid: id as u32,
                message_id_header: format!("<m{id}@x>"),
                from_addr: "x@a.example".into(),
                subject: format!("subject {id}"),
                body_text: "hello".into(),
                labels: labels.iter().map(|l| l.to_string()).collect(),
                received_at: 1_700_000_000 + id,
                ..Default::default()
            };
            upsert_message(c, &m, Container::Feed)?;
            wf::refresh_thread_labels(c, thr)?;
        }
        let ids = |q: &str| -> Vec<i64> {
            let mut v: Vec<i64> = search(c, &parse(q), &[], 1_800_000_000, 50)
                .unwrap()
                .into_iter()
                .map(|h| h.thread.gm_thrid)
                .collect();
            v.sort();
            v
        };
        assert_eq!(ids("project:big-deal"), vec![1, 4]);
        assert_eq!(ids("project:ACME"), vec![2, 4]);
        assert_eq!(ids("project:acme -project:big-deal"), vec![2]);
        assert_eq!(ids("project:acme hello"), vec![2, 4]);
        assert!(
            ids("project:work").is_empty(),
            "plain labels are not projects"
        );
        assert!(ids("project:nope").is_empty());
        Ok(())
    })
    .unwrap();
}
