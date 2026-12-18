//! Aggregate tables of migration 023 (v20 WP-A): `sender_stats` and `contacts`.
//!
//! Triggers on `messages` keep both current (insert, delete incl. purge / cascade, re-ingest
//! of the sender). [`rebuild`] fills them from stored mail: at start (once per
//! [`VERSION`] and set of own addresses) and lazily through [`ensure`] in readers that need
//! "mine" (`contacts.sent`). It is idempotent and is the drift guard.

use rusqlite::{Connection, OptionalExtension};

use super::DbResult;

/// Bump to force a rebuild at the next start.
pub const VERSION: &str = "1";
const KEY_V: &str = "stats_v";
const KEY_ME: &str = "stats_me";
/// Messages per rebuild batch.
const BATCH: i64 = 5000;

fn kv(conn: &Connection, key: &str) -> DbResult<Option<String>> {
    Ok(conn
        .prepare_cached("SELECT value FROM app_kv WHERE key = ?1")?
        .query_row([key], |r| r.get(0))
        .optional()?)
}

fn kv_set(conn: &Connection, key: &str, value: &str) -> DbResult<()> {
    conn.prepare_cached(
        "INSERT INTO app_kv (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    )?
    .execute([key, value])?;
    Ok(())
}

/// Own addresses, trimmed, lowercase, sorted, distinct.
fn norm(me: &[String]) -> Vec<String> {
    let mut v: Vec<String> = me
        .iter()
        .map(|m| m.trim().to_ascii_lowercase())
        .filter(|m| !m.is_empty())
        .collect();
    v.sort();
    v.dedup();
    v
}

/// Own addresses the stats were last built for (`app_kv` `stats_me`).
pub(crate) fn stored_me(conn: &Connection) -> DbResult<Option<Vec<String>>> {
    Ok(kv(conn, KEY_ME)?.map(|s| serde_json::from_str(&s).unwrap_or_default()))
}

/// Rebuild both tables when the version or the own addresses changed (start-up call).
/// Returns whether it rebuilt.
pub fn rebuild(conn: &Connection, me: &[String]) -> DbResult<bool> {
    let me = norm(me);
    if kv(conn, KEY_V)?.as_deref() == Some(VERSION) && stored_me(conn)? == Some(me.clone()) {
        return Ok(false);
    }
    rebuild_now(conn, &me)?;
    Ok(true)
}

/// For readers: rebuild only when the tables were never built or `me` adds an address
/// (the stored set grows to the union, so callers with smaller sets never thrash).
pub fn ensure(conn: &Connection, me: &[String]) -> DbResult<()> {
    let me = norm(me);
    let stored = stored_me(conn)?;
    let built = kv(conn, KEY_V)?.as_deref() == Some(VERSION);
    let covered = stored
        .as_ref()
        .is_some_and(|s| me.iter().all(|m| s.contains(m)));
    if built && covered {
        return Ok(());
    }
    let mut all = stored.unwrap_or_default();
    all.extend(me);
    rebuild_now(conn, &norm(&all))
}

/// Unconditional rebuild with `me` (normalized) as the own addresses. Batches of
/// [`BATCH`] messages, each in its own savepoint (works inside an outer transaction).
pub fn rebuild_now(conn: &Connection, me: &[String]) -> DbResult<()> {
    let me_json = serde_json::to_string(me)?;
    conn.execute_batch("SAVEPOINT stats_reset")?;
    let reset = (|| -> DbResult<()> {
        kv_set(conn, KEY_ME, &me_json)?;
        conn.execute("DELETE FROM app_kv WHERE key = ?1", [KEY_V])?;
        conn.execute_batch("DELETE FROM sender_stats; DELETE FROM contacts;")?;
        Ok(())
    })();
    finish(conn, "stats_reset", reset)?;
    let (lo, hi): (Option<i64>, Option<i64>) =
        conn.query_row("SELECT MIN(id), MAX(id) FROM messages", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    if let (Some(lo), Some(hi)) = (lo, hi) {
        let mut start = lo;
        while start <= hi {
            let end = start + BATCH - 1;
            conn.execute_batch("SAVEPOINT stats_batch")?;
            let r = batch(conn, start, end);
            finish(conn, "stats_batch", r)?;
            start = end + 1;
        }
    }
    kv_set(conn, KEY_V, VERSION)
}

fn finish(conn: &Connection, sp: &str, r: DbResult<()>) -> DbResult<()> {
    match r {
        Ok(()) => {
            conn.execute_batch(&format!("RELEASE {sp}"))?;
            Ok(())
        }
        Err(e) => {
            let _ = conn.execute_batch(&format!("ROLLBACK TO {sp}; RELEASE {sp}"));
            Err(e)
        }
    }
}

/// Add messages with `lo <= id <= hi` to both tables (same rules as the insert trigger).
fn batch(conn: &Connection, lo: i64, hi: i64) -> DbResult<()> {
    conn.prepare_cached(
        "INSERT INTO sender_stats (addr, n, bulk, name, last_at)
         SELECT lower(from_addr), COUNT(*), MAX(headers_json LIKE '%\"list-unsubscribe\"%'),
                MAX(from_name), MAX(received_at)
         FROM messages WHERE id BETWEEN ?1 AND ?2 AND from_addr != ''
         GROUP BY lower(from_addr)
         ON CONFLICT(addr) DO UPDATE SET n = n + excluded.n, bulk = max(bulk, excluded.bulk),
             name = max(name, excluded.name), last_at = max(last_at, excluded.last_at)",
    )?
    .execute([lo, hi])?;
    conn.prepare_cached(
        "INSERT INTO contacts (email, recv, last_at)
         SELECT lower(from_addr), COUNT(*), MAX(received_at)
         FROM messages WHERE id BETWEEN ?1 AND ?2 AND from_addr != ''
         GROUP BY lower(from_addr)
         ON CONFLICT(email) DO UPDATE SET recv = recv + excluded.recv,
             last_at = max(last_at, excluded.last_at)",
    )?
    .execute([lo, hi])?;
    conn.prepare_cached(
        "INSERT INTO contacts (email, sent, recv, last_at)
         SELECT email, SUM(mine), SUM(NOT mine), MAX(received_at)
         FROM stats_rcpt WHERE id BETWEEN ?1 AND ?2 GROUP BY email
         ON CONFLICT(email) DO UPDATE SET sent = sent + excluded.sent,
             recv = recv + excluded.recv, last_at = max(last_at, excluded.last_at)",
    )?
    .execute([lo, hi])?;
    // Name: from my newest mail to the address that carries one (bare column of MAX()).
    conn.prepare_cached(
        "UPDATE contacts SET name = s.name, name_at = s.at
         FROM (SELECT email, name, MAX(received_at) AS at FROM stats_rcpt
               WHERE id BETWEEN ?1 AND ?2 AND mine AND name != '' GROUP BY email) s
         WHERE contacts.email = s.email AND s.at >= contacts.name_at",
    )?
    .execute([lo, hi])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use crate::db::threads::{Container, NewMessage, upsert_message};

    type Snap = (
        Vec<(String, i64, i64, String, i64)>,
        Vec<(String, String, i64, i64, i64)>,
    );

    fn snap(c: &Connection) -> Snap {
        let s = c
            .prepare("SELECT addr, n, bulk, name, last_at FROM sender_stats ORDER BY addr")
            .unwrap()
            .query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let k = c
            .prepare("SELECT email, name, sent, recv, last_at FROM contacts ORDER BY email")
            .unwrap()
            .query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        (s, k)
    }

    fn msg(id: i64, thr: i64, from: &str, name: &str, to: &[&str], cc: &[&str]) -> NewMessage {
        let mut headers = crate::workflow::Headers::default();
        if id % 3 == 0 {
            headers.insert("list-unsubscribe".into(), "<https://u.example/x>".into());
        }
        NewMessage {
            gm_msgid: id,
            gm_thrid: thr,
            imap_uid: id as u32,
            message_id_header: format!("<{id}@t>"),
            from_addr: from.into(),
            from_name: name.into(),
            to_addrs: to.iter().map(|s| s.to_string()).collect(),
            cc_addrs: cc.iter().map(|s| s.to_string()).collect(),
            subject: "s".into(),
            body_text: "b".into(),
            received_at: 1000 + id,
            headers,
            ..Default::default()
        }
    }

    fn me() -> Vec<String> {
        vec!["Me@Mine.example".into()]
    }

    fn seed(c: &mut Connection) {
        let rows = [
            msg(1, 1, "ann@x.example", "Ann", &["me@mine.example"], &[]),
            msg(
                2,
                1,
                "me@mine.example",
                "Me",
                &["\"Ann A.\" <ANN@x.example>"],
                &["bob@y.example"],
            ),
            msg(3, 2, "news@list.example", "News", &["me@mine.example"], &[]),
            msg(
                4,
                2,
                "News@List.example",
                "News Team",
                &["me@mine.example"],
                &[],
            ),
            msg(
                5,
                3,
                "me@mine.example",
                "Me",
                &["Carl <carl@z.example>", "bad address"],
                &["ann@x.example"],
            ),
            msg(
                6,
                3,
                "carl@z.example",
                "",
                &["me@mine.example", "x <y>"],
                &["Bob B <bob@y.example>"],
            ),
            msg(7, 4, "", "", &["me@mine.example"], &[]),
            msg(
                8,
                5,
                "me@mine.example",
                "Me",
                &["Ann Newer <ann@x.example>"],
                &[],
            ),
        ];
        for m in rows {
            upsert_message(c, &m, Container::NeedsAnswer).unwrap();
        }
    }

    #[test]
    fn triggers_match_a_fresh_rebuild_after_ingest_and_purge() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            rebuild(c, &me())?; // empty DB: stores `me` and the version
            seed(c);
            let live = snap(c);
            assert!(
                !rebuild(c, &me())?,
                "nothing to do when version and me match"
            );
            rebuild_now(c, &norm(&me()))?;
            assert_eq!(snap(c), live);
            // Re-ingest (upsert DO UPDATE) changes nothing.
            upsert_message(
                c,
                &msg(3, 2, "news@list.example", "News", &["me@mine.example"], &[]),
                Container::Feed,
            )?;
            assert_eq!(snap(c), live);
            // Purge: a message, then a whole thread (cascade).
            c.execute("DELETE FROM messages WHERE gm_msgid = 6", [])?;
            c.execute("DELETE FROM threads WHERE gm_thrid = 1", [])?;
            let after = snap(c);
            rebuild_now(c, &norm(&me()))?;
            let fresh = snap(c);
            // n / sent / recv are exact; name / bulk / last_at only grow (documented).
            let counts = |s: &Snap| {
                (
                    s.0.iter().map(|r| (r.0.clone(), r.1)).collect::<Vec<_>>(),
                    s.1.iter()
                        .map(|r| (r.0.clone(), r.2, r.3))
                        .collect::<Vec<_>>(),
                )
            };
            assert_eq!(counts(&after), counts(&fresh));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn contacts_parse_like_parse_addr() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            rebuild(c, &me())?;
            seed(c);
            let (s, k) = snap(c);
            let news = s.iter().find(|r| r.0 == "news@list.example").unwrap();
            assert_eq!(
                (news.1, news.2),
                (2, 1),
                "two messages, case-insensitive, bulk"
            );
            let ann = k.iter().find(|r| r.0 == "ann@x.example").unwrap();
            // sent: msg 2, 5 (cc), 8; recv: msg 1 as sender. Name from my newest mail.
            assert_eq!((ann.1.as_str(), ann.2, ann.3), ("Ann Newer", 3, 1));
            let bob = k.iter().find(|r| r.0 == "bob@y.example").unwrap();
            assert_eq!((bob.2, bob.3), (1, 1));
            assert!(
                !k.iter()
                    .any(|r| r.0.contains(' ') || r.0 == "y" || r.0.is_empty())
            );
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn ensure_grows_me_and_rebuilds_once() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            seed(c); // no stored `me`: every recipient counts as received
            ensure(c, &me())?;
            let sent: i64 = c.query_row(
                "SELECT sent FROM contacts WHERE email = 'ann@x.example'",
                [],
                |r| r.get(0),
            )?;
            assert_eq!(sent, 3);
            ensure(c, &[])?; // subset: no rebuild
            assert_eq!(stored_me(c)?, Some(vec!["me@mine.example".to_string()]));
            ensure(c, &["other@mine.example".into()])?;
            assert_eq!(stored_me(c)?.unwrap().len(), 2);
            Ok(())
        })
        .unwrap();
    }
}
