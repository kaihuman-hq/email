//! How many messages each sender address has sent: one aggregate query per list.

use std::collections::HashMap;

use rusqlite::{Connection, params_from_iter};

use super::DbResult;

/// Message counts keyed by lowercased address, for the distinct `addrs` (case-insensitive).
/// Addresses with no messages are absent.
pub fn counts(conn: &Connection, addrs: &[&str]) -> DbResult<HashMap<String, i64>> {
    let mut distinct: Vec<String> = addrs
        .iter()
        .filter(|a| !a.is_empty())
        .map(|a| a.to_lowercase())
        .collect();
    distinct.sort();
    distinct.dedup();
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
    Ok(out)
}

/// Count query for `n` addresses. Messages of deleted (trashed) threads do not count.
fn query(n: usize) -> String {
    let marks = vec!["?"; n].join(",");
    format!(
        "SELECT lower(m.from_addr), COUNT(*) FROM messages m
         JOIN threads t ON t.gm_thrid = m.gm_thrid AND t.trashed_at IS NULL
         WHERE m.from_addr COLLATE NOCASE IN ({marks})
         GROUP BY m.from_addr COLLATE NOCASE"
    )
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
    fn query_uses_the_index() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let plan: Vec<String> = c
                .prepare(&format!("EXPLAIN QUERY PLAN {}", query(2)))?
                .query_map(["a", "b"], |r| r.get::<_, String>(3))?
                .collect::<Result<_, _>>()?;
            assert!(
                plan.iter().any(|p| p.contains("idx_messages_from_nocase")),
                "{plan:?}"
            );
            Ok(())
        })
        .unwrap();
    }
}
