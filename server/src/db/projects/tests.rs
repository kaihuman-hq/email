use super::*;
use crate::db::Db;
use crate::db::threads::{Container, NewMessage, upsert_message};

fn msg(msgid: i64, thrid: i64, from: &str, to: &[&str], labels: &[&str]) -> NewMessage {
    NewMessage {
        gm_msgid: msgid,
        gm_thrid: thrid,
        imap_uid: msgid as u32,
        message_id_header: format!("<{msgid}@t>"),
        from_addr: from.into(),
        from_name: format!("N{msgid}"),
        to_addrs: to.iter().map(|s| s.to_string()).collect(),
        subject: "s".into(),
        body_text: "body".into(),
        labels: labels.iter().map(|s| s.to_string()).collect(),
        received_at: msgid * 10,
        ..Default::default()
    }
}

fn with_db(f: impl FnOnce(&mut Connection) -> DbResult<()>) {
    let db = Db::open_in_memory().unwrap();
    db.with_conn(f).unwrap();
}

fn queue_cmds(c: &Connection) -> Vec<(Option<i64>, String)> {
    c.prepare("SELECT gm_thrid, cmd FROM imap_queue ORDER BY id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn job_keys(c: &Connection) -> Vec<String> {
    imap_jobs::list_label_rows(c, 50)
        .unwrap()
        .into_iter()
        .map(|r| r.key)
        .collect()
}

#[test]
fn name_rules() {
    assert_eq!(valid_name("  Acme ").unwrap(), "Acme");
    for bad in ["", "  ", "a/b", "\\x", ".", "..", "a\nb"] {
        assert!(valid_name(bad).is_err(), "{bad:?}");
    }
    assert!(valid_name(&"x".repeat(60)).is_ok());
    assert!(valid_name(&"x".repeat(61)).is_err());
    assert!(valid_name("Straße 2026").is_ok());
    assert_eq!(name_of("Projects/Acme"), Some("Acme"));
    assert_eq!(name_of("Projects/"), None);
    assert_eq!(name_of("Projects"), None);
    assert_eq!(name_of("Work"), None);
    assert!(editable("Acme") && !editable("A/B"));
    assert_eq!(slug("Big Deal"), "big-deal");
    assert_eq!(derived_hue("Acme"), derived_hue("acme"));
    assert!((0..360).contains(&derived_hue("x")));
}

#[test]
fn create_lists_and_queues_job_and_refuses_case_duplicates() {
    with_db(|c| {
        assert_eq!(create(c, " Acme ", 5).unwrap(), "Acme");
        assert!(matches!(create(c, "acme", 5), Err(ProjectError::Exists)));
        assert!(matches!(create(c, "a/b", 5), Err(ProjectError::Invalid(_))));
        assert_eq!(names(c)?, vec!["Acme"]);
        assert_eq!(job_keys(c), vec!["label:create:projects/acme"]);
        // Hidden from labels.
        wf::add_gmail_label(c, "Projects")?;
        wf::add_gmail_label(c, "Work")?;
        let l: Vec<String> = wf::list_labels(c)?.into_iter().map(|l| l.name).collect();
        assert_eq!(l, vec!["Work"]);
        let s = summary(c, "ACME", &[])?.unwrap();
        assert_eq!(
            (s.name.as_str(), s.label.as_str(), s.threads),
            ("Acme", "Projects/Acme", 0)
        );
        assert!(s.editable);
        Ok(())
    });
}

#[test]
fn add_remove_thread_is_thread_wide_and_queued() {
    with_db(|c| {
        upsert_message(
            c,
            &msg(1, 100, "a@x.example", &["me@x.example"], &[]),
            Container::Feed,
        )?;
        upsert_message(
            c,
            &msg(2, 100, "me@x.example", &["a@x.example"], &[]),
            Container::Feed,
        )?;
        create(c, "Acme", 1).unwrap();
        assert!(set_thread(c, 100, "Acme", true, 1)?);
        assert!(!set_thread(c, 100, "Acme", true, 1)?, "already in");
        let info = wf::thread_info(c, 100)?.unwrap();
        assert_eq!(info.projects, vec!["Acme"]);
        assert!(info.labels.is_empty());
        let q = queue_cmds(c);
        assert_eq!(q.len(), 1);
        assert_eq!(q[0].0, Some(100));
        assert!(
            q[0].1.contains("\"uids\":[]") && q[0].1.contains("Projects/Acme"),
            "{}",
            q[0].1
        );
        let s = summary(c, "Acme", &["me@x.example".into()])?.unwrap();
        assert_eq!((s.threads, s.unread_threads, s.contacts), (1, 1, 2));
        assert!(set_thread(c, 100, "Acme", false, 2)?);
        assert!(thread_projects(c, 100)?.is_empty());
        assert_eq!(queue_cmds(c).len(), 2);
        Ok(())
    });
}

#[test]
fn rename_rewrites_tables_queue_pending_and_jobs() {
    with_db(|c| {
        upsert_message(
            c,
            &msg(1, 100, "a@x.example", &[], &["Projects/Acme"]),
            Container::Feed,
        )?;
        wf::refresh_thread_labels(c, 100)?;
        wf::add_gmail_label(c, "Projects/Acme")?;
        wf::add_gmail_label(c, "Projects/Taken")?;
        set_thread(c, 100, "Acme", false, 1)?; // queue row naming the old label
        set_thread(c, 100, "Acme", true, 1)?;
        add_pending(c, "<o@x>", "o1", "Projects/Acme", 1)?;
        assert!(matches!(
            rename(c, "Acme", "taken", 2),
            Err(ProjectError::Exists)
        ));
        assert!(matches!(
            rename(c, "Nope", "X", 2),
            Err(ProjectError::NotFound)
        ));
        assert_eq!(rename(c, "acme", "Beta", 2).unwrap(), "Beta");
        assert_eq!(thread_projects(c, 100)?, vec!["Beta"]);
        assert!(names(c)?.contains(&"Beta".to_string()));
        assert!(!names(c)?.contains(&"Acme".to_string()));
        let json: String = c.query_row(
            "SELECT labels_json FROM messages WHERE gm_msgid=1",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(json, "[\"Projects/Beta\"]");
        for (_, cmd) in queue_cmds(c) {
            assert!(
                !cmd.contains("Projects/Acme") && cmd.contains("Projects/Beta"),
                "{cmd}"
            );
        }
        assert_eq!(
            pending_for_outbox(c, "o1")?.as_deref(),
            Some("Projects/Beta")
        );
        assert_eq!(job_keys(c), vec!["label:rename:projects/acme"]);
        assert_eq!(
            pending_label_names(c)?,
            (vec!["Projects/Acme".into()], vec!["Projects/Beta".into()])
        );
        // LIST echo while the job waits: old name not re-added, new one kept.
        wf::replace_gmail_labels(c, &["Projects/Acme".into(), "Projects/Taken".into()])?;
        assert_eq!(names(c)?, vec!["Beta", "Taken"]);
        let mut fetched = vec!["Projects/Acme".to_string(), "\\Inbox".into()];
        guard_labels(c, &mut fetched)?;
        assert_eq!(fetched, vec!["Projects/Beta", "\\Inbox"]);
        // Case-only rename is fine.
        assert_eq!(rename(c, "Beta", "BETA", 3).unwrap(), "BETA");
        Ok(())
    });
}

#[test]
fn rename_or_delete_of_uncreated_project_rewrites_the_create_job() {
    with_db(|c| {
        create(c, "Acme", 1).unwrap();
        rename(c, "Acme", "Beta", 2).unwrap();
        assert_eq!(job_keys(c), vec!["label:create:projects/beta"]);
        delete(c, "Beta", 3).unwrap();
        assert!(job_keys(c).is_empty());
        assert!(names(c)?.is_empty());
        Ok(())
    });
}

#[test]
fn delete_removes_local_labels_and_queues_job() {
    with_db(|c| {
        upsert_message(
            c,
            &msg(1, 100, "a@x.example", &[], &["Projects/Acme", "Work"]),
            Container::Feed,
        )?;
        upsert_message(
            c,
            &msg(2, 200, "a@x.example", &[], &["Projects/Acme"]),
            Container::Done,
        )?;
        wf::refresh_thread_labels(c, 100)?;
        wf::refresh_thread_labels(c, 200)?;
        add_pending(c, "<o@x>", "o1", "Projects/Acme", 1)?;
        assert!(matches!(delete(c, "A/B", 2), Err(ProjectError::NotFound)));
        assert_eq!(delete(c, "acme", 2).unwrap(), 2);
        assert!(names(c)?.is_empty());
        assert_eq!(wf::thread_labels(c, 100)?, vec!["Work"]);
        assert!(pending_for_outbox(c, "o1")?.is_none());
        assert_eq!(job_keys(c), vec!["label:delete:projects/acme"]);
        let mut l = vec!["Projects/Acme".to_string()];
        guard_labels(c, &mut l)?;
        assert!(l.is_empty());
        Ok(())
    });
}

#[test]
fn nested_gmail_label_is_read_only() {
    with_db(|c| {
        wf::add_gmail_label(c, "Projects/A/B")?;
        let s = list(c, &[])?;
        assert_eq!((s[0].name.as_str(), s[0].editable), ("A/B", false));
        assert!(matches!(
            rename(c, "A/B", "C", 1),
            Err(ProjectError::ReadOnly)
        ));
        assert!(matches!(delete(c, "A/B", 1), Err(ProjectError::ReadOnly)));
        Ok(())
    });
}

#[test]
fn contacts_count_from_to_cc_mine_and_skip_trash() {
    with_db(|c| {
        let me = vec!["me@x.example".to_string()];
        let mut m1 = msg(
            1,
            100,
            "ann@x.example",
            &["me@x.example"],
            &["Projects/Acme"],
        );
        m1.cc_addrs = vec!["Bob <bob@x.example>".into()];
        upsert_message(c, &m1, Container::Feed)?;
        upsert_message(
            c,
            &msg(2, 100, "me@x.example", &["Ann <ann@x.example>"], &[]),
            Container::Feed,
        )?;
        upsert_message(
            c,
            &msg(3, 300, "eve@x.example", &[], &["Projects/Acme"]),
            Container::Feed,
        )?;
        wf::refresh_thread_labels(c, 100)?;
        wf::refresh_thread_labels(c, 300)?;
        c.execute("UPDATE threads SET trashed_at = 1 WHERE gm_thrid = 300", [])?;
        let l = contacts(c, "Projects/Acme", &me)?;
        let get = |a: &str| l.iter().find(|x| x.addr == a).cloned();
        let ann = get("ann@x.example").unwrap();
        assert_eq!((ann.recv, ann.sent, ann.mine), (1, 1, false));
        assert_eq!(ann.name, "Ann");
        let bob = get("bob@x.example").unwrap();
        assert_eq!((bob.recv, bob.sent), (0, 0));
        assert!(get("me@x.example").unwrap().mine);
        assert!(get("eve@x.example").is_none(), "trashed thread skipped");
        Ok(())
    });
}

#[test]
fn pending_applies_at_ingest_and_on_sent_and_prunes() {
    with_db(|c| {
        upsert_message(c, &msg(1, 100, "a@x.example", &[], &[]), Container::Feed)?;
        create(c, "Acme", 1).unwrap();
        let email = crate::sender::OutgoingEmail {
            message_id: "<out@x>".into(),
            in_reply_to: Some("<1@t>".into()),
            ..Default::default()
        };
        let id = crate::db::outbox::enqueue(c, "me@x.example", &serde_json::to_string(&email)?, 0)?;
        add_pending(c, "<out@x>", &id, "Projects/Acme", now_unix())?;
        assert_eq!(apply_on_sent(c, &id)?, Some(100));
        assert_eq!(thread_projects(c, 100)?, vec!["Acme"]);
        assert!(pending_for_outbox(c, &id)?.is_some(), "kept until ingest");
        // Sent copy ingested into a new thread (e.g. APPEND provider).
        upsert_message(c, &msg(9, 900, "me@x.example", &[], &[]), Container::Done)?;
        assert!(apply_at_ingest(c, 900, "<out@x>")?);
        assert_eq!(thread_projects(c, 900)?, vec!["Acme"]);
        assert!(pending_for_outbox(c, &id)?.is_none());
        assert!(!apply_at_ingest(c, 900, "<out@x>")?);
        add_pending(c, "<old@x>", "o2", "Projects/Acme", 0)?;
        add_pending(c, "<new@x>", "o3", "Projects/Acme", now_unix())?;
        assert_eq!(prune_pending(c, now_unix())?, 1);
        Ok(())
    });
}

#[test]
fn outbox_cancel_and_discard_drop_pending() {
    with_db(|c| {
        let a = crate::db::outbox::enqueue(c, "me@x.example", "{}", i64::MAX / 2)?;
        add_pending(c, "<a@x>", &a, "Projects/Acme", 1)?;
        assert!(crate::db::outbox::cancel(c, &a, 0)?);
        assert!(pending_for_outbox(c, &a)?.is_none());
        let b = crate::db::outbox::enqueue(c, "me@x.example", "{}", 0)?;
        crate::db::outbox::mark_failed(c, &b, "x")?;
        add_pending(c, "<b@x>", &b, "Projects/Acme", 1)?;
        assert!(crate::db::outbox::discard_failed(c, &b)?);
        assert!(pending_for_outbox(c, &b)?.is_none());
        let d = crate::db::outbox::enqueue(c, "me@x.example", "{}", i64::MAX / 2)?;
        crate::db::outbox::set_batch(c, &d, "bt")?;
        add_pending(c, "<d@x>", &d, "Projects/Acme", 1)?;
        assert!(crate::db::outbox::cancel_batch(c, "bt", 0)?);
        assert!(pending_for_outbox(c, &d)?.is_none());
        Ok(())
    });
}

#[test]
fn utf7_names_roundtrip() {
    for n in ["Geschäft", "日本語", "Tom & Jerry"] {
        let l = label_of(n);
        let enc = crate::imap::labels::encode(&l);
        assert_eq!(crate::imap::labels::normalize(&enc), l);
    }
}
