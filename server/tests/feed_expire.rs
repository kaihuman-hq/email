//! F4: unread Feed / Records mail older than N days goes to Done (`via = expire`).

use email_server::db::expire::expire_feed;
use email_server::db::threads::{NewMessage, upsert_message};
use email_server::db::{Container, Db};

const DAY: i64 = 86_400;
const NOW: i64 = 1_800_000_000;

fn add(db: &Db, id: i64, c: Container, age_days: i64, read: bool) {
    db.with_conn(|conn| {
        let m = NewMessage {
            gm_msgid: id,
            gm_thrid: id,
            imap_uid: id as u32,
            message_id_header: format!("<m{id}@x>"),
            from_addr: "news@x.com".into(),
            subject: format!("s{id}"),
            body_text: "hi".into(),
            received_at: NOW - age_days * DAY,
            is_read: read,
            ..Default::default()
        };
        upsert_message(conn, &m, c)?;
        Ok(())
    })
    .unwrap();
}

fn container(db: &Db, id: i64) -> String {
    db.with_conn(|c| {
        Ok(c.query_row(
            "SELECT container FROM threads WHERE gm_thrid = ?1",
            [id],
            |r| r.get::<_, String>(0),
        )?)
    })
    .unwrap()
}

fn sql(db: &Db, q: &str) {
    db.with_conn(|c| {
        c.execute_batch(q)?;
        Ok(())
    })
    .unwrap();
}

#[test]
fn moves_old_unread_and_keeps_the_rest() {
    let db = Db::open_in_memory().unwrap();
    add(&db, 1, Container::Feed, 10, false); // moves
    add(&db, 2, Container::Feed, 10, true); // read
    add(&db, 3, Container::Feed, 10, false); // flagged
    add(&db, 4, Container::Feed, 10, false); // to do
    add(&db, 5, Container::Feed, 10, false); // project
    add(&db, 6, Container::Feed, 2, false); // young
    add(&db, 7, Container::PaperTrail, 40, false); // records, moves
    add(&db, 8, Container::PaperTrail, 20, false); // records, young for 30
    add(&db, 9, Container::Feed, 10, false); // pinned
    add(&db, 10, Container::Feed, 10, false); // snoozed
    sql(
        &db,
        "UPDATE messages SET flagged = 1 WHERE gm_thrid = 3;
         UPDATE threads SET pinned = 1 WHERE gm_thrid = 9;
         UPDATE threads SET snoozed_until = 9999999999, snooze_prev = 'feed' WHERE gm_thrid = 10;
         INSERT INTO thread_labels(gm_thrid, label) VALUES (4, 'To do'), (5, 'Projects/X');",
    );
    let me = vec!["me@gmail.com".to_string()];
    let moved = db.with_conn(|c| expire_feed(c, NOW, 7, 30, &me)).unwrap();
    let mut moved = moved;
    moved.sort();
    assert_eq!(moved, vec![1, 7]);
    for (id, want) in [
        (1, "done"),
        (2, "feed"),
        (3, "feed"),
        (4, "feed"),
        (5, "feed"),
    ] {
        assert_eq!(container(&db, id), want, "thread {id}");
    }
    assert_eq!(container(&db, 7), "done");
    for id in [6, 8, 9, 10] {
        assert_ne!(container(&db, id), "done", "thread {id}");
    }
    let logged: Vec<(i64, String, String)> = db
        .with_conn(|c| {
            let mut s =
                c.prepare("SELECT gm_thrid, action, via FROM triage_log ORDER BY gm_thrid")?;
            Ok(s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<Result<_, _>>()?)
        })
        .unwrap();
    assert_eq!(
        logged,
        vec![
            (1, "done".into(), "expire".into()),
            (7, "done".into(), "expire".into())
        ]
    );
}

#[test]
fn zero_is_off() {
    let db = Db::open_in_memory().unwrap();
    add(&db, 1, Container::Feed, 100, false);
    add(&db, 2, Container::PaperTrail, 100, false);
    let moved = db.with_conn(|c| expire_feed(c, NOW, 0, 0, &[])).unwrap();
    assert!(moved.is_empty());
    assert_eq!(container(&db, 1), "feed");
    let moved = db.with_conn(|c| expire_feed(c, NOW, 0, 30, &[])).unwrap();
    assert_eq!(moved, vec![2]);
    assert_eq!(container(&db, 1), "feed");
}
