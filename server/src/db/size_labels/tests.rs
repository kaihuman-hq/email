use super::*;
use crate::db::Db;
use crate::db::threads::{Container, NewMessage, set_container, upsert_message};

const MB: u64 = 1024 * 1024;

fn msg(c: &mut Connection, id: i64, thr: i64, container: Container, size: Option<u64>) {
    let m = NewMessage {
        gm_msgid: id,
        gm_thrid: thr,
        imap_uid: id as u32,
        message_id_header: format!("<{id}@t>"),
        from_addr: "a@x.com".into(),
        subject: "s".into(),
        received_at: id,
        labels: vec!["Work".into()],
        ..Default::default()
    };
    upsert_message(c, &m, container).unwrap();
    if let Some(n) = size {
        set_size(c, id, n).unwrap();
    }
}

fn thread_size(c: &Connection, thr: i64) -> i64 {
    c.query_row(
        "SELECT size_bytes FROM threads WHERE gm_thrid = ?1",
        [thr],
        |r| r.get(0),
    )
    .unwrap()
}

fn applied(c: &Connection, thr: i64) -> Option<String> {
    c.query_row(
        "SELECT size_label FROM threads WHERE gm_thrid = ?1",
        [thr],
        |r| r.get(0),
    )
    .unwrap()
}

fn labels_of(c: &Connection, msgid: i64) -> Vec<String> {
    let j: String = c
        .query_row(
            "SELECT labels_json FROM messages WHERE gm_msgid = ?1",
            [msgid],
            |r| r.get(0),
        )
        .unwrap();
    serde_json::from_str(&j).unwrap()
}

fn queued(c: &Connection) -> Vec<(Option<i64>, Op)> {
    c.prepare("SELECT gm_thrid, cmd FROM imap_queue ORDER BY id")
        .unwrap()
        .query_map([], |r| {
            let cmd: String = r.get(1)?;
            Ok((r.get(0)?, serde_json::from_str(&cmd).unwrap()))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn mark_done(c: &Connection) {
    // No message without a size: the first batch marks the backfill done.
    assert!(backfill_batch(c, 10).unwrap().is_empty());
    assert!(backfill_done(c).unwrap());
}

#[test]
fn bucket_thresholds() {
    assert_eq!(bucket(0), None);
    assert_eq!(bucket(MB as i64), None);
    assert_eq!(bucket(MB as i64 + 1), Some(LABEL_1));
    assert_eq!(bucket(5 * MB as i64), Some(LABEL_1));
    assert_eq!(bucket(5 * MB as i64 + 1), Some(LABEL_5));
    assert_eq!(bucket(10 * MB as i64 + 1), Some(LABEL_10));
}

#[test]
fn triggers_keep_thread_size() {
    Db::open_in_memory()
        .unwrap()
        .with_conn(|c| {
            msg(c, 1, 10, Container::Done, Some(3 * MB));
            msg(c, 2, 10, Container::Done, Some(4 * MB));
            msg(c, 3, 10, Container::Done, None);
            assert_eq!(thread_size(c, 10), 7 * MB as i64);
            c.execute("DELETE FROM messages WHERE gm_msgid = 1", [])?;
            assert_eq!(thread_size(c, 10), 4 * MB as i64);
            set_size(c, 3, MB)?;
            assert_eq!(thread_size(c, 10), 5 * MB as i64);
            Ok(())
        })
        .unwrap();
}

#[test]
fn due_query_uses_the_partial_index() {
    Db::open_in_memory()
        .unwrap()
        .with_conn(|c| {
            // `INDEXED BY` fails to prepare when the index cannot serve the query.
            due(c, 10)?;
            Ok(())
        })
        .unwrap();
}

#[test]
fn nothing_is_labeled_before_the_backfill_is_done() {
    Db::open_in_memory()
        .unwrap()
        .with_conn(|c| {
            msg(c, 1, 10, Container::Done, Some(2 * MB));
            msg(c, 2, 11, Container::Done, None);
            assert_eq!(reconcile(c, 1, 100)?, 0);
            assert!(queued(c).is_empty());
            Ok(())
        })
        .unwrap();
}

#[test]
fn done_threads_get_one_bucket_and_lose_it_when_they_leave() {
    Db::open_in_memory()
        .unwrap()
        .with_conn(|c| {
            msg(c, 1, 10, Container::Done, Some(11 * MB));
            msg(c, 2, 11, Container::Done, Some(6 * MB));
            msg(c, 3, 12, Container::Done, Some(2 * MB));
            msg(c, 4, 13, Container::Done, Some(MB / 2));
            msg(c, 5, 14, Container::Feed, Some(20 * MB));
            mark_done(c);
            assert_eq!(reconcile(c, 1, 100)?, 3);
            assert_eq!(applied(c, 10).as_deref(), Some(LABEL_10));
            assert_eq!(applied(c, 11).as_deref(), Some(LABEL_5));
            assert_eq!(applied(c, 12).as_deref(), Some(LABEL_1));
            assert_eq!(applied(c, 13), None);
            assert_eq!(applied(c, 14), None);
            assert_eq!(
                labels_of(c, 1),
                vec!["Work".to_string(), LABEL_10.to_string()]
            );
            let q = queued(c);
            assert_eq!(q.len(), 3);
            assert_eq!(
                q[0],
                (
                    Some(10),
                    Op::Labels {
                        uids: vec![],
                        add: vec![LABEL_10.into()],
                        remove: vec![LABEL_5.into(), LABEL_1.into()],
                    }
                )
            );
            let names: Vec<String> = crate::db::workflow::list_labels(c)?
                .into_iter()
                .map(|l| l.name)
                .collect();
            assert!(names.iter().any(|n| n == LABEL_10), "{names:?}");
            // Nothing left to do.
            assert_eq!(reconcile(c, 1, 100)?, 0);

            // Leaves Done: label removed.
            set_container(c, 10, Container::NeedsAnswer)?;
            assert_eq!(reconcile(c, 2, 100)?, 1);
            assert_eq!(applied(c, 10), None);
            assert_eq!(labels_of(c, 1), vec!["Work".to_string()]);
            let q = queued(c);
            assert_eq!(
                q.last().unwrap().1,
                Op::Labels {
                    uids: vec![],
                    add: vec![],
                    remove: ALL.iter().map(|s| s.to_string()).collect(),
                }
            );
            Ok(())
        })
        .unwrap();
}

#[test]
fn new_message_rebuckets_and_relabels_the_whole_thread() {
    Db::open_in_memory()
        .unwrap()
        .with_conn(|c| {
            msg(c, 1, 10, Container::Done, Some(2 * MB));
            mark_done(c);
            reconcile(c, 1, 100)?;
            assert_eq!(applied(c, 10).as_deref(), Some(LABEL_1));
            // Small new message, same bucket: still relabeled so it carries the label too.
            msg(c, 2, 10, Container::Done, Some(1000));
            assert_eq!(applied(c, 10).as_deref(), Some("?"));
            assert_eq!(reconcile(c, 2, 100)?, 1);
            assert_eq!(applied(c, 10).as_deref(), Some(LABEL_1));
            assert!(labels_of(c, 2).contains(&LABEL_1.to_string()));
            // Large one: bucket moves up.
            msg(c, 3, 10, Container::Done, Some(4 * MB));
            reconcile(c, 3, 100)?;
            assert_eq!(applied(c, 10).as_deref(), Some(LABEL_5));
            assert_eq!(
                labels_of(c, 1),
                vec!["Work".to_string(), LABEL_5.to_string()]
            );
            Ok(())
        })
        .unwrap();
}

#[test]
fn trashed_threads_keep_their_label() {
    Db::open_in_memory()
        .unwrap()
        .with_conn(|c| {
            msg(c, 1, 10, Container::Done, Some(2 * MB));
            msg(c, 2, 11, Container::Done, Some(2 * MB));
            mark_done(c);
            crate::db::trash::trash(c, 11)?;
            assert_eq!(reconcile(c, 1, 100)?, 1);
            assert_eq!(applied(c, 11), None);
            crate::db::trash::trash(c, 10)?;
            assert_eq!(reconcile(c, 2, 100)?, 0);
            assert_eq!(applied(c, 10).as_deref(), Some(LABEL_1));
            Ok(())
        })
        .unwrap();
}

#[test]
fn backfill_walks_messages_without_size_and_resumes() {
    Db::open_in_memory()
        .unwrap()
        .with_conn(|c| {
            for i in 1..=5 {
                msg(c, i, 10, Container::Done, None);
            }
            let b = backfill_batch(c, 2)?;
            assert_eq!(b.len(), 2);
            let last = b.last().unwrap().0;
            // UID 2 is gone in Gmail: no size comes back, it is not asked again.
            record_sizes(c, &[(b[0].1, 3 * MB)], last)?;
            let b2 = backfill_batch(c, 10)?;
            assert_eq!(b2.iter().map(|x| x.1).collect::<Vec<_>>(), vec![3, 4, 5]);
            record_sizes(c, &[(3, MB), (4, MB), (5, MB)], b2.last().unwrap().0)?;
            assert!(!backfill_done(c)?);
            assert!(backfill_batch(c, 10)?.is_empty());
            assert!(backfill_done(c)?);
            assert_eq!(thread_size(c, 10), 6 * MB as i64);
            Ok(())
        })
        .unwrap();
}
