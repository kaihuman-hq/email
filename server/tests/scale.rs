//! v20 WP-A: the aggregate tables of migration 023 stay equal to a fresh rebuild through
//! ingest, re-ingest, trash, untrash and purge, and the readers built on them agree with a
//! plain scan of `messages`.

use std::collections::HashMap;

use email_server::db::threads::{Container, NewMessage, upsert_message};
use email_server::db::{Db, contacts, delete_log, sender_counts, stats, trash};
use rusqlite::Connection;

const ME: &str = "me@mine.example";

fn msg(id: i64, thr: i64, from: &str, to: &[&str]) -> NewMessage {
    let mut headers = email_server::workflow::Headers::default();
    if id % 4 == 0 {
        headers.insert("list-unsubscribe".into(), "<https://u.example>".into());
    }
    NewMessage {
        gm_msgid: id,
        gm_thrid: thr,
        imap_uid: id as u32,
        message_id_header: format!("<{id}@scale>"),
        from_addr: from.into(),
        from_name: format!("N{}", id % 3),
        to_addrs: to.iter().map(|s| s.to_string()).collect(),
        subject: "s".into(),
        body_text: "b".into(),
        received_at: 1_000 + id,
        headers,
        ..Default::default()
    }
}

fn seed(c: &mut Connection) {
    let people = [
        "ann@x.example",
        "Bob@Y.example",
        "carl@z.example",
        "news@list.example",
    ];
    for id in 1..=60i64 {
        let thr = 1 + id / 3;
        let p = people[(id % 4) as usize];
        let m = if id % 5 == 0 {
            let to = format!("Peer {id} <{}>", people[((id + 1) % 4) as usize]);
            msg(id, thr, ME, &[to.as_str()])
        } else {
            msg(id, thr, p, &[ME])
        };
        upsert_message(c, &m, Container::NeedsAnswer).unwrap();
    }
}

type Rows = Vec<(String, i64, i64)>;

/// Counts of both tables (name / bulk / last_at only grow and are not compared after purge).
fn counts(c: &Connection) -> (Rows, Rows) {
    let q = |sql: &str| -> Rows {
        c.prepare(sql)
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    (
        q("SELECT addr, n, 0 FROM sender_stats ORDER BY addr"),
        q("SELECT email, sent, recv FROM contacts ORDER BY email"),
    )
}

fn fresh(c: &Connection) -> (Rows, Rows) {
    stats::rebuild_now(c, &[ME.to_string()]).unwrap();
    counts(c)
}

/// Messages per sender in threads that are not trashed: the pre-v20 definition.
fn scan(c: &Connection) -> HashMap<String, i64> {
    c.prepare(
        "SELECT lower(m.from_addr), COUNT(*) FROM messages m
         JOIN threads t ON t.gm_thrid = m.gm_thrid AND t.trashed_at IS NULL
         WHERE m.from_addr != '' GROUP BY lower(m.from_addr)",
    )
    .unwrap()
    .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
    .unwrap()
    .collect::<Result<_, _>>()
    .unwrap()
}

#[test]
fn tables_follow_ingest_trash_and_purge() {
    let db = Db::open_in_memory().unwrap();
    db.with_conn(|c| {
        stats::rebuild(c, &[ME.to_string()])?;
        seed(c);
        let live = counts(c);
        assert_eq!(fresh(c), live, "after ingest");

        // Re-ingest with a new sender for one message moves its count.
        upsert_message(
            c,
            &msg(7, 3, "carl@z.example", &[ME]),
            Container::NeedsAnswer,
        )?;
        let live = counts(c);
        assert_eq!(fresh(c), live, "after re-ingest");

        // Trash keeps the tables (subtracted on read); untrash restores the view.
        let addrs = [
            "ann@x.example",
            "bob@y.example",
            "carl@z.example",
            "news@list.example",
        ];
        assert!(trash::trash(c, 2)?);
        assert!(trash::trash(c, 5)?);
        let got = sender_counts::counts(c, &addrs)?;
        let want = scan(c);
        for a in addrs {
            assert_eq!(got.get(a), want.get(a), "{a} while trashed");
        }
        trash::untrash(c, 5)?;
        let got = sender_counts::counts(c, &addrs)?;
        let want = scan(c);
        for a in addrs {
            assert_eq!(got.get(a), want.get(a), "{a} after untrash");
        }

        // Purge (cascade from threads) subtracts.
        let uids: Vec<u32> = c
            .prepare("SELECT imap_uid FROM messages WHERE gm_thrid = 2")?
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        trash::purge(c, 2, &uids)?;
        let live = counts(c);
        assert_eq!(fresh(c), live, "after purge");
        let got = sender_counts::counts(c, &addrs)?;
        let want = scan(c);
        for a in addrs {
            assert_eq!(got.get(a), want.get(a), "{a} after purge");
        }
        Ok(())
    })
    .unwrap();
}

#[test]
fn existing_mailbox_is_filled_by_rebuild() {
    let db = Db::open_in_memory().unwrap();
    db.with_conn(|c| {
        stats::rebuild(c, &[ME.to_string()])?;
        seed(c);
        let live = counts(c);
        // As after migration 023 on a mailbox with mail: empty tables, no version key.
        c.execute_batch(
            "DELETE FROM sender_stats; DELETE FROM contacts;
             DELETE FROM app_kv WHERE key IN ('stats_v', 'stats_me');",
        )?;
        assert!(stats::rebuild(c, &[ME.to_string()])?);
        assert_eq!(counts(c), live);
        assert!(
            !stats::rebuild(c, &[ME.to_string()])?,
            "second start does nothing"
        );

        let wrote = delete_log::wrote_to(c, &[ME.to_string()])?;
        assert!(wrote.contains("ann@x.example") && wrote.contains("bob@y.example"));
        let s = contacts::suggest(c, "b", &[ME.to_string()], 8)?;
        assert_eq!(s.first().map(|x| x.email.as_str()), Some("bob@y.example"));
        Ok(())
    })
    .unwrap();
}
