//! One-time keys of browser sends (offline outbox): a replayed `POST /send` with a key that was
//! already used answers with the first send instead of queuing the mail again.

use rusqlite::{Connection, OptionalExtension, params};

use super::DbError;

/// Keys are kept this long; a replay comes within minutes or days, never later.
pub const KEEP_SECS: i64 = 30 * 86_400;

/// What a key's first send queued.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Used {
    pub outbox_id: String,
    pub later: bool,
    pub send_at: i64,
}

/// Outcome of claiming a key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Claim {
    /// New key: this request sends the mail.
    Fresh,
    /// The first request with this key is still being handled.
    Busy,
    /// Already sent: answer with this.
    Done(Used),
}

/// A key is 1-64 ASCII letters, digits or `-` (the browser uses `crypto.randomUUID()`).
pub fn valid(key: &str) -> bool {
    (1..=64).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Claim `key`, dropping keys older than [`KEEP_SECS`].
pub fn claim(c: &Connection, key: &str, now: i64) -> Result<Claim, DbError> {
    c.execute(
        "DELETE FROM send_keys WHERE created_at < ?1",
        [now - KEEP_SECS],
    )?;
    let n = c.execute(
        "INSERT OR IGNORE INTO send_keys (key, created_at) VALUES (?1, ?2)",
        params![key, now],
    )?;
    if n == 1 {
        return Ok(Claim::Fresh);
    }
    let row: Option<(Option<String>, bool, i64)> = c
        .query_row(
            "SELECT outbox_id, later, send_at FROM send_keys WHERE key = ?1",
            [key],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    Ok(match row {
        Some((Some(outbox_id), later, send_at)) => Claim::Done(Used {
            outbox_id,
            later,
            send_at,
        }),
        _ => Claim::Busy,
    })
}

/// Record what the key's send queued.
pub fn finish(c: &Connection, key: &str, u: &Used) -> Result<(), DbError> {
    c.execute(
        "UPDATE send_keys SET outbox_id = ?2, later = ?3, send_at = ?4 WHERE key = ?1",
        params![key, u.outbox_id, u.later, u.send_at],
    )?;
    Ok(())
}

/// The send was refused: the key may be used again.
pub fn release(c: &Connection, key: &str) -> Result<(), DbError> {
    c.execute(
        "DELETE FROM send_keys WHERE key = ?1 AND outbox_id IS NULL",
        [key],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(include_str!("../../migrations/046_send_keys.sql"))
            .unwrap();
        c
    }

    #[test]
    fn claim_then_finish_then_replay() {
        let c = db();
        assert_eq!(claim(&c, "k", 100).unwrap(), Claim::Fresh);
        assert_eq!(claim(&c, "k", 101).unwrap(), Claim::Busy);
        let u = Used {
            outbox_id: "o1".into(),
            later: false,
            send_at: 110,
        };
        finish(&c, "k", &u).unwrap();
        assert_eq!(claim(&c, "k", 102).unwrap(), Claim::Done(u));
    }

    #[test]
    fn release_frees_only_unfinished_keys() {
        let c = db();
        claim(&c, "a", 1).unwrap();
        release(&c, "a").unwrap();
        assert_eq!(claim(&c, "a", 2).unwrap(), Claim::Fresh);
        finish(
            &c,
            "a",
            &Used {
                outbox_id: "o".into(),
                later: true,
                send_at: 9,
            },
        )
        .unwrap();
        release(&c, "a").unwrap();
        assert!(matches!(claim(&c, "a", 3).unwrap(), Claim::Done(_)));
    }

    #[test]
    fn old_keys_expire() {
        let c = db();
        claim(&c, "a", 0).unwrap();
        finish(
            &c,
            "a",
            &Used {
                outbox_id: "o".into(),
                later: false,
                send_at: 0,
            },
        )
        .unwrap();
        assert_eq!(claim(&c, "a", KEEP_SECS + 1).unwrap(), Claim::Fresh);
    }

    #[test]
    fn key_shape() {
        assert!(valid("123e4567-e89b-12d3-a456-426614174000"));
        assert!(!valid(""));
        assert!(!valid("a b"));
        assert!(!valid(&"k".repeat(65)));
    }
}
