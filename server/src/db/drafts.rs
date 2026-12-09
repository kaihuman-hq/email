//! Drafts on the server (v22 WP-C, migration 026). One row per compose slot; the browser keeps
//! its localStorage copy as the first write and syncs here. An older `updated_at` than the stored
//! one loses (the caller answers 409 with the stored row).

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::DbResult;

/// Max bytes of body + fields per draft.
pub const MAX_BYTES: usize = 256 * 1024;
/// Max rows; the oldest (`updated_at`) are dropped beyond this.
pub const MAX_ROWS: i64 = 200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Draft {
    pub key: String,
    pub body: String,
    /// JSON object text (to, cc, bcc, subject, mode, ...).
    pub fields: String,
    pub updated_at: i64,
}

/// Outcome of a write.
#[derive(Debug, PartialEq, Eq)]
pub enum Put {
    Saved,
    /// The stored copy is newer; it is returned unchanged.
    Stale(Draft),
}

/// `new`, `<thrid>`, `resend:<id>`: ASCII letters, digits, `:`, `_`, `-`; 1 to 80 bytes.
pub fn valid_key(k: &str) -> bool {
    (1..=80).contains(&k.len())
        && k.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'-'))
}

pub fn get(conn: &Connection, key: &str) -> DbResult<Option<Draft>> {
    Ok(conn
        .query_row(
            "SELECT key, body, fields, updated_at FROM drafts WHERE key = ?1",
            [key],
            |r| {
                Ok(Draft {
                    key: r.get(0)?,
                    body: r.get(1)?,
                    fields: r.get(2)?,
                    updated_at: r.get(3)?,
                })
            },
        )
        .optional()?)
}

/// Stores `d` unless the stored copy is newer. Keeps at most [`MAX_ROWS`] rows.
pub fn put(conn: &mut Connection, d: &Draft) -> DbResult<Put> {
    let tx = conn.transaction()?;
    if let Some(old) = get(&tx, &d.key)?
        && old.updated_at > d.updated_at
    {
        return Ok(Put::Stale(old));
    }
    tx.execute(
        "INSERT INTO drafts (key, body, fields, updated_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(key) DO UPDATE SET body = ?2, fields = ?3, updated_at = ?4",
        params![d.key, d.body, d.fields, d.updated_at],
    )?;
    tx.execute(
        "DELETE FROM drafts WHERE key IN (
           SELECT key FROM drafts ORDER BY updated_at DESC, key LIMIT -1 OFFSET ?1)",
        [MAX_ROWS],
    )?;
    tx.commit()?;
    Ok(Put::Saved)
}

/// True when a row was removed.
pub fn delete(conn: &Connection, key: &str) -> DbResult<bool> {
    Ok(conn.execute("DELETE FROM drafts WHERE key = ?1", [key])? > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        let mut c = Connection::open_in_memory().unwrap();
        crate::db::migrate(&mut c).unwrap();
        c
    }
    fn d(key: &str, at: i64) -> Draft {
        Draft {
            key: key.into(),
            body: format!("b{at}"),
            fields: "{}".into(),
            updated_at: at,
        }
    }

    #[test]
    fn older_write_loses() {
        let mut c = conn();
        assert_eq!(put(&mut c, &d("new", 10)).unwrap(), Put::Saved);
        assert_eq!(put(&mut c, &d("new", 5)).unwrap(), Put::Stale(d("new", 10)));
        assert_eq!(put(&mut c, &d("new", 10)).unwrap(), Put::Saved);
        assert_eq!(get(&c, "new").unwrap(), Some(d("new", 10)));
    }

    #[test]
    fn keeps_newest_rows() {
        let mut c = conn();
        for i in 0..(MAX_ROWS + 3) {
            put(&mut c, &d(&format!("k{i}"), i)).unwrap();
        }
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM drafts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, MAX_ROWS);
        assert!(get(&c, "k0").unwrap().is_none());
        assert!(get(&c, &format!("k{}", MAX_ROWS + 2)).unwrap().is_some());
    }

    #[test]
    fn keys() {
        assert!(valid_key("new") && valid_key("123") && valid_key("resend:ab-1_2"));
        assert!(!valid_key("") && !valid_key("a/b") && !valid_key(&"x".repeat(81)));
    }
}
