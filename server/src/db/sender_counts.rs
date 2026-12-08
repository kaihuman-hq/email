//! How many messages each sender address has sent: one aggregate query per list.

use std::collections::HashMap;

use rusqlite::{Connection, params_from_iter};

use super::DbResult;

/// Message counts keyed by lowercased address, for the distinct `addrs` (case-insensitive).
/// Addresses with no messages are absent. Reads `sender_stats` (migration 023) and subtracts
/// messages of deleted (trashed) threads.
pub fn counts(conn: &Connection, addrs: &[&str]) -> DbResult<HashMap<String, i64>> {
    let distinct = distinct(addrs);
    let mut out = HashMap::new();
    if distinct.is_empty() {
        return Ok(out);
    }
    let mut stmt = conn.prepare(&query(distinct.len()))?;
    let rows = stmt.query_map(params_from_iter(&distinct), |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
    })?;
    for row in rows {
        let (a, n) = row?;
        out.insert(a, n);
    }
    for (a, n) in trashed(conn, Some(&distinct))? {
        if let Some(v) = out.get_mut(&a) {
            *v -= n;
        }
    }
    out.retain(|_, n| *n > 0);
    Ok(out)
}

/// Lowercased, sorted, distinct, non-empty.
fn distinct(addrs: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = addrs
        .iter()
        .filter(|a| !a.is_empty())
        .map(|a| a.to_lowercase())
        .collect();
    v.sort();
    v.dedup();
    v
}

/// Count query for `n` addresses (primary key of `sender_stats`).
fn query(n: usize) -> String {
    let marks = vec!["?"; n].join(",");
    format!("SELECT addr, n FROM sender_stats WHERE addr IN ({marks})")
}

/// Messages in trashed (not yet purged) threads per lowercased sender address, for `addrs`
/// (`None` = every sender). Starts from the trashed threads (`idx_threads_trashed`), so it
/// costs what the Trash holds, not what the mailbox holds.
pub(crate) fn trashed(
    conn: &Connection,
    addrs: Option<&[String]>,
) -> DbResult<HashMap<String, i64>> {
    let base = "SELECT lower(m.from_addr), COUNT(*)
         FROM threads t CROSS JOIN messages m INDEXED BY idx_messages_thread ON m.gm_thrid = t.gm_thrid
         WHERE t.trashed_at IS NOT NULL AND m.from_addr != ''";
    let mut out = HashMap::new();
    let mut push = |r: &rusqlite::Row| -> rusqlite::Result<()> {
        out.insert(r.get::<_, String>(0)?, r.get::<_, i64>(1)?);
        Ok(())
    };
    match addrs {
        Some([]) => {}
        Some(a) => {
            let marks = vec!["?"; a.len()].join(",");
            let mut stmt = conn.prepare(&format!(
                "{base} AND m.from_addr COLLATE NOCASE IN ({marks}) GROUP BY lower(m.from_addr)"
            ))?;
            let mut rows = stmt.query(params_from_iter(a))?;
            while let Some(r) = rows.next()? {
                push(r)?;
            }
        }
        None => {
            let mut stmt = conn.prepare_cached(&format!("{base} GROUP BY lower(m.from_addr)"))?;
            let mut rows = stmt.query([])?;
            while let Some(r) = rows.next()? {
                push(r)?;
            }
        }
    }
    Ok(out)
}

/// The pre-v20 reader (scan of `messages`), kept to check the new one against.
#[cfg(test)]
fn old_counts(conn: &Connection, addrs: &[&str]) -> DbResult<HashMap<String, i64>> {
    let distinct = distinct(addrs);
    let mut out = HashMap::new();
    if distinct.is_empty() {
        return Ok(out);
    }
    let marks = vec!["?"; distinct.len()].join(",");
    let mut stmt = conn.prepare(&format!(
        "SELECT lower(m.from_addr), COUNT(*) FROM messages m
         JOIN threads t ON t.gm_thrid = m.gm_thrid AND t.trashed_at IS NULL
         WHERE m.from_addr COLLATE NOCASE IN ({marks})
         GROUP BY m.from_addr COLLATE NOCASE"
    ))?;
    let rows = stmt.query_map(params_from_iter(&distinct), |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
    })?;
    for row in rows {
        let (a, n) = row?;
        out.insert(a, n);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Container;
    use crate::db::Db;
    use crate::db::threads::{NewMessage, upsert_message};

    fn add(c: &mut Connection, id: i64, from: &str) {
        let m = NewMessage {
            gm_msgid: id,
            gm_thrid: id,
            imap_uid: id as u32,
            message_id_header: format!("<{id}@t>"),
            from_addr: from.into(),
            subject: "s".into(),
            body_text: "b".into(),
            received_at: id,
            ..Default::default()
        };
        upsert_message(c, &m, Container::NeedsAnswer).unwrap();
    }

    #[test]
    fn counts_case_insensitive_and_absent() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            add(c, 1, "Ann@x.com");
            add(c, 2, "ann@x.com");
            add(c, 3, "ANN@X.COM");
            add(c, 4, "bob@x.com");
            let m = counts(
                c,
                &["ann@X.com", "ann@x.com", "bob@x.com", "none@x.com", ""],
            )?;
            assert_eq!(m.get("ann@x.com"), Some(&3));
            assert_eq!(m.get("bob@x.com"), Some(&1));
            assert!(!m.contains_key("none@x.com"));
            assert!(counts(c, &[])?.is_empty());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn deleted_threads_do_not_count() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            add(c, 1, "ann@x.com");
            add(c, 2, "ann@x.com");
            assert!(crate::db::trash::trash(c, 2)?);
            assert_eq!(counts(c, &["ann@x.com"])?.get("ann@x.com"), Some(&1));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn new_matches_old_with_case_variants_and_trash() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            add(c, 1, "Ann@x.com");
            add(c, 2, "ann@x.com");
            add(c, 3, "ANN@X.COM");
            add(c, 4, "bob@x.com");
            add(c, 5, "Bob@X.com");
            add(c, 6, "gone@x.com");
            add(c, 7, "");
            assert!(crate::db::trash::trash(c, 2)?);
            assert!(crate::db::trash::trash(c, 4)?);
            assert!(crate::db::trash::trash(c, 6)?);
            let q = [
                "ann@x.com",
                "BOB@x.com",
                "gone@x.com",
                "none@x.com",
                "",
                "Ann@X.com",
            ];
            let new = counts(c, &q)?;
            assert_eq!(new, old_counts(c, &q)?);
            assert_eq!(new.get("ann@x.com"), Some(&2));
            assert_eq!(new.get("bob@x.com"), Some(&1));
            assert!(!new.contains_key("gone@x.com"), "net 0 is absent");
            Ok(())
        })
        .unwrap();
    }

    fn plan(c: &Connection, sql: &str, args: &[&str]) -> Vec<String> {
        c.prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .unwrap()
            .query_map(params_from_iter(args), |r| r.get::<_, String>(3))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    #[test]
    fn query_uses_the_primary_key() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let p = plan(c, &query(2), &["a", "b"]);
            assert!(
                p.iter()
                    .any(|p| p.contains("sqlite_autoindex_sender_stats_1")
                        || p.contains("PRIMARY KEY")),
                "{p:?}"
            );
            assert!(!p.iter().any(|p| p.contains("SCAN")), "{p:?}");
            let p = plan(
                c,
                "SELECT lower(m.from_addr), COUNT(*)
                 FROM threads t CROSS JOIN messages m INDEXED BY idx_messages_thread ON m.gm_thrid = t.gm_thrid
                 WHERE t.trashed_at IS NOT NULL AND m.from_addr != ''
                   AND m.from_addr COLLATE NOCASE IN (?, ?) GROUP BY lower(m.from_addr)",
                &["a", "b"],
            );
            assert!(!p.iter().any(|p| p.contains("SCAN m")), "{p:?}");
            assert!(p.iter().any(|p| p.contains("idx_threads_trashed")), "{p:?}");
            Ok(())
        })
        .unwrap();
    }
}
