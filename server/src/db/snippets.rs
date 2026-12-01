//! Text snippets for the composer (`;name` + Space). Names `[a-z0-9_-]{1,32}`, body ≤ 8 KiB.

use rusqlite::{Connection, params};
use serde::Serialize;

use super::DbResult;

pub const MAX_NAME: usize = 32;
pub const MAX_BODY: usize = 8 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Snippet {
    pub name: String,
    pub body: String,
}

/// Lowercased name, or a message saying what is wrong with it.
pub fn valid_name(raw: &str) -> Result<String, &'static str> {
    let n = raw.trim().trim_start_matches(';').to_ascii_lowercase();
    if n.is_empty() || n.len() > MAX_NAME {
        return Err("name must be 1 to 32 characters");
    }
    if !n
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
    {
        return Err("name may use only a-z, 0-9, - and _");
    }
    Ok(n)
}

pub fn valid_body(body: &str) -> Result<(), &'static str> {
    if body.trim().is_empty() {
        return Err("snippet text is empty");
    }
    if body.len() > MAX_BODY {
        return Err("snippet text is longer than 8 KiB");
    }
    Ok(())
}

pub fn list(conn: &Connection) -> DbResult<Vec<Snippet>> {
    let mut stmt = conn.prepare_cached("SELECT name, body FROM snippets ORDER BY name")?;
    let rows = stmt.query_map([], |r| {
        Ok(Snippet {
            name: r.get(0)?,
            body: r.get(1)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Insert or replace (`name` must already be valid).
pub fn upsert(conn: &Connection, name: &str, body: &str, now: i64) -> DbResult<()> {
    conn.execute(
        "INSERT INTO snippets (name, body, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(name) DO UPDATE SET body = excluded.body, updated_at = excluded.updated_at",
        params![name, body, now],
    )?;
    Ok(())
}

pub fn delete(conn: &Connection, name: &str) -> DbResult<bool> {
    Ok(conn.execute("DELETE FROM snippets WHERE name = ?1", [name])? > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;

    #[test]
    fn names_and_bodies_validate() {
        assert_eq!(valid_name(" ;Thanks-2_x ").unwrap(), "thanks-2_x");
        assert!(valid_name("").is_err());
        assert!(valid_name("a b").is_err());
        assert!(valid_name("é").is_err());
        assert!(valid_name(&"a".repeat(33)).is_err());
        assert!(valid_name(&"a".repeat(32)).is_ok());
        assert!(valid_body("hi").is_ok());
        assert!(valid_body("  \n").is_err());
        assert!(valid_body(&"x".repeat(MAX_BODY)).is_ok());
        assert!(valid_body(&"x".repeat(MAX_BODY + 1)).is_err());
    }

    #[test]
    fn upsert_list_delete() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            upsert(c, "b", "two", 1)?;
            upsert(c, "a", "one", 1)?;
            upsert(c, "b", "TWO", 2)?;
            let l = list(c)?;
            assert_eq!(
                l,
                vec![
                    Snippet {
                        name: "a".into(),
                        body: "one".into()
                    },
                    Snippet {
                        name: "b".into(),
                        body: "TWO".into()
                    },
                ]
            );
            assert!(delete(c, "a")?);
            assert!(!delete(c, "a")?);
            assert_eq!(list(c)?.len(), 1);
            Ok(())
        })
        .unwrap();
    }
}
