//! `/notify/info`: which new threads notify, and the badge count.

use email_server::db::Container;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::web::notify_routes::compute;

fn add(c: &mut rusqlite::Connection, id: i64, from: &str, cont: Container) {
    let m = NewMessage {
        gm_msgid: id,
        gm_thrid: id,
        imap_uid: id as u32,
        message_id_header: format!("<m{id}@x>"),
        from_addr: from.into(),
        from_name: "Ann".into(),
        subject: format!("subj {id}"),
        body_text: "hello".into(),
        labels: vec!["\\Inbox".into()],
        received_at: 1_700_000_000 + id,
        ..Default::default()
    };
    upsert_message(c, &m, cont).unwrap();
}

#[test]
fn notifies_only_screener_and_needs_answer_from_others() {
    let db = email_server::db::Db::open_in_memory().unwrap();
    let me = vec!["me@a.com".to_string()];
    db.with_conn(|c| {
        add(c, 1, "ann@x.com", Container::Screener);
        add(c, 2, "ann@x.com", Container::NeedsAnswer);
        add(c, 3, "ann@x.com", Container::Feed);
        add(c, 4, "ann@x.com", Container::Done);
        add(c, 5, "ME@a.com", Container::NeedsAnswer);
        let i = compute(c, &me, Some(1), "important")?;
        assert!(i.notify && i.from == "Ann" && i.subject == "subj 1" && !i.snippet.is_empty());
        assert!(compute(c, &me, Some(2), "important")?.notify);
        for id in [3, 4, 5, 99] {
            assert!(
                !compute(c, &me, Some(id), "important")?.notify,
                "thread {id}"
            );
        }
        // Badge: unread threads in screener + needs-answer (own mail counts as unread? it is
        // whatever the thread row says), never feed/done.
        let b = compute(c, &me, None, "important")?;
        assert!(!b.notify && b.badge >= 2 && b.badge <= 3);
        Ok(())
    })
    .unwrap();
}
