//! Sent mail (mobile Sent view): live threads holding a message from one of my addresses,
//! ordered by my newest sent message in each (`sent_at DESC, gm_thrid DESC`), keyset paged on
//! that pair. Same "mine" test as search `in:sent` / `from:me` (`from_addr` in my addresses,
//! case-insensitive; index `idx_messages_from_cover`).

use rusqlite::Connection;
use rusqlite::types::Value;

use super::DbResult;
use super::keyset::Cursor;
use super::threads::{THREAD_COLS, ThreadRow};

/// A sent thread: the row, the time of my newest message in it and that message's recipients
/// (raw To then Cc entries).
pub struct SentRow {
    pub thread: ThreadRow,
    pub sent_at: i64,
    pub to: Vec<String>,
}

impl SentRow {
    /// Keyset cursor of this row (`sent_at`, not `last_message_at`).
    pub fn cursor(&self) -> Cursor {
        Cursor {
            at: self.sent_at,
            id: self.thread.gm_thrid,
        }
    }
}

/// `?1, ?2, …` for `me`, starting at `?first`.
fn holes(me: &[String], first: usize) -> String {
    (0..me.len())
        .map(|i| format!("?{}", first + i))
        .collect::<Vec<_>>()
        .join(", ")
}

fn mine_cte(me: &[String], first: usize) -> String {
    format!(
        "WITH s AS (SELECT gm_thrid, MAX(received_at) AS at FROM messages
         WHERE from_addr COLLATE NOCASE IN ({}) GROUP BY gm_thrid)",
        holes(me, first)
    )
}

/// Up to `limit` sent threads after `after`.
pub fn list_after(
    c: &Connection,
    me: &[String],
    after: Option<Cursor>,
    limit: i64,
) -> DbResult<Vec<SentRow>> {
    if me.is_empty() {
        return Ok(Vec::new());
    }
    let mut p: Vec<Value> = vec![limit.into()];
    p.extend(me.iter().map(|a| Value::from(a.clone())));
    let ks = match after {
        Some(k) => {
            let n = p.len() + 1;
            p.push(k.at.into());
            p.push(k.id.into());
            format!(" AND (s.at, t.gm_thrid) < (?{n}, ?{})", n + 1)
        }
        None => String::new(),
    };
    let sql = format!(
        "{} SELECT {THREAD_COLS}, s.at AS sent_at FROM s JOIN threads t ON t.gm_thrid = s.gm_thrid
         WHERE t.trashed_at IS NULL{ks} ORDER BY s.at DESC, t.gm_thrid DESC LIMIT ?1",
        mine_cte(me, 2)
    );
    let mut st = c.prepare(&sql)?;
    let rows = st
        .query_map(rusqlite::params_from_iter(p), |r| {
            Ok((ThreadRow::from_row(r)?, r.get::<_, i64>("sent_at")?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut to_q = c.prepare(&format!(
        "SELECT to_addrs, cc_addrs FROM messages WHERE gm_thrid = ?1
         AND from_addr COLLATE NOCASE IN ({}) ORDER BY received_at DESC, id DESC LIMIT 1",
        holes(me, 2)
    ))?;
    rows.into_iter()
        .map(|(thread, sent_at)| {
            let mut q: Vec<Value> = vec![thread.gm_thrid.into()];
            q.extend(me.iter().map(|a| Value::from(a.clone())));
            let (to, cc): (String, String) = to_q
                .query_row(rusqlite::params_from_iter(q), |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })?;
            let mut all: Vec<String> = serde_json::from_str(&to).unwrap_or_default();
            all.extend(serde_json::from_str::<Vec<String>>(&cc).unwrap_or_default());
            Ok(SentRow {
                thread,
                sent_at,
                to: all,
            })
        })
        .collect()
}

/// Number of threads [`list_after`] lists.
pub fn count(c: &Connection, me: &[String]) -> DbResult<i64> {
    if me.is_empty() {
        return Ok(0);
    }
    Ok(c.query_row(
        &format!(
            "{} SELECT COUNT(*) FROM s JOIN threads t ON t.gm_thrid = s.gm_thrid
             WHERE t.trashed_at IS NULL",
            mine_cte(me, 1)
        ),
        rusqlite::params_from_iter(me.iter()),
        |r| r.get(0),
    )?)
}
