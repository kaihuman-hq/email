//! Search result snapshots (fix2): page 1 ranks the results once and keeps the ordered thread ids
//! in the database; tails (`/search?q=&snap=<key>&n=<position>`) read the next ids from it, so
//! new mail and own removals never shift a page (`best` rank depends on the time and on corpus
//! statistics, so re-ranking per page could repeat or skip rows). Snapshots live in the table
//! `search_snaps` (migration 034): they survive a restart, last 24 h after their last use, at
//! most 64 are kept. A tail whose snapshot is gone answers `stale` (the client refreshes the
//! list); page 1 with an unknown key ranks anew. A snapshot that was cut at its size grows on demand;
//! threads ranked anew then are appended when they are not in it yet.

use rusqlite::{Connection, OptionalExtension, params};

use super::DbResult;
use super::search::{self, Ranked};
use super::search_query::Query;
use super::threads::SearchHit;

/// Snapshots kept (oldest use dropped first).
const KEEP: i64 = 64;
/// Seconds a snapshot stays after its last use.
const TTL: i64 = 24 * 3600;
/// Thread ids ranked for a new snapshot (at least the first page and one more).
pub const FIRST: i64 = 200;

struct Snap {
    key: String,
    q: String,
    now: i64,
    ranked: Ranked,
    /// The ranking stopped at its limit: more threads may follow.
    cut: bool,
}

fn new_key() -> String {
    use ring::rand::{SecureRandom, SystemRandom};
    let mut b = [0u8; 8];
    // Only uniqueness matters; the OS random source failing leaves a time-based key.
    if SystemRandom::new().fill(&mut b).is_err() {
        b = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0)
            .to_le_bytes();
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn find(conn: &Connection, key: &str, q: &str) -> DbResult<Option<Snap>> {
    if key.is_empty() {
        return Ok(None);
    }
    let min_at = super::now_unix() - TTL;
    let row = conn
        .query_row(
            "SELECT now, ranked, cut FROM search_snaps WHERE key = ?1 AND q = ?2 AND at >= ?3",
            params![key, q, min_at],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            },
        )
        .optional()?;
    // An unreadable row counts as missing.
    Ok(row.and_then(|(now, json, cut)| {
        let ranked: Ranked = serde_json::from_str(&json).ok()?;
        Some(Snap {
            key: key.to_string(),
            q: q.to_string(),
            now,
            ranked,
            cut: cut != 0,
        })
    }))
}

fn store(conn: &Connection, s: &Snap) -> DbResult<()> {
    let json = serde_json::to_string(&s.ranked).unwrap_or_default();
    let at = super::now_unix();
    conn.execute(
        "INSERT OR REPLACE INTO search_snaps (key, q, now, ranked, cut, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![s.key, s.q, s.now, json, s.cut as i64, at],
    )?;
    conn.execute(
        "DELETE FROM search_snaps WHERE at < ?1 OR key IN
           (SELECT key FROM search_snaps ORDER BY at DESC, rowid DESC LIMIT -1 OFFSET ?2)",
        params![at - TTL, KEEP],
    )?;
    Ok(())
}

/// One page of results.
pub struct Page {
    pub hits: Vec<SearchHit>,
    pub step: u8,
    /// Snapshot key for the next tail.
    pub key: String,
    /// More ids follow position `n + size`.
    pub more: bool,
    /// A tail asked for a snapshot that is gone (expired, other query): no rows; the client
    /// refreshes the whole list instead of mixing a new ranking into the old one.
    pub stale: bool,
    /// Ladder step 5 (fix3): (typed word, word searched instead).
    pub fixed: Vec<(String, String)>,
}

/// Results at positions `n .. n + size` of the snapshot `key` (or of a new one when `key` is
/// empty or unknown). `raw` = the query text (a snapshot only serves its own query). Tail rows
/// are re-checked against the query's thread conditions (a trashed thread drops out).
#[allow(clippy::too_many_arguments)]
pub fn page(
    conn: &Connection,
    raw: &str,
    q: &Query,
    me: &[String],
    now: i64,
    key: &str,
    n: i64,
    size: i64,
) -> DbResult<Page> {
    let n = n.max(0);
    let end = n + size;
    let mut snap = match find(conn, key, raw)? {
        Some(s) => s,
        None if n > 0 && !key.is_empty() => {
            return Ok(Page {
                hits: Vec::new(),
                step: 1,
                key: key.to_string(),
                more: false,
                stale: true,
                fixed: Vec::new(),
            });
        }
        None => {
            let limit = FIRST.max(end + 1);
            let ranked = search::rank(conn, q, me, now, limit)?;
            Snap {
                key: new_key(),
                q: raw.to_string(),
                now,
                cut: ranked.ids.len() as i64 >= limit,
                ranked,
            }
        }
    };
    if snap.cut && (snap.ranked.ids.len() as i64) <= end {
        // Grow: rank more at the snapshot's time; keep its order, append what is new.
        let limit = (snap.ranked.ids.len() as i64 * 2).max(end + 1);
        let more = search::rank(conn, q, me, snap.now, limit)?;
        // Another ladder step now (its threads were trashed meanwhile): its ids would need that
        // step's words to show, so the snapshot ends here.
        if more.step != snap.ranked.step {
            snap.cut = false;
        }
        let have: std::collections::HashSet<i64> = snap.ranked.ids.iter().copied().collect();
        if snap.cut {
            // Mail newer than the snapshot waits for the next refresh (as on earlier pages).
            let mut st = conn.prepare_cached(
                "SELECT 1 FROM threads WHERE gm_thrid = ?1 AND last_message_at > ?2",
            )?;
            let mut fresh = Vec::new();
            for id in more.ids.iter().filter(|id| !have.contains(id)) {
                if !st.exists(rusqlite::params![id, snap.now])? {
                    fresh.push(*id);
                }
            }
            snap.ranked.ids.extend(fresh);
            snap.cut = more.ids.len() as i64 >= limit;
        }
    }
    let len = snap.ranked.ids.len() as i64;
    let window = &snap.ranked.ids[(n.min(len) as usize)..(end.min(len) as usize)];
    let hits = search::hydrate(conn, q, me, now, &snap.ranked, window, n > 0)?;
    let out = Page {
        hits,
        step: snap.ranked.step,
        key: snap.key.clone(),
        more: len > end || snap.cut,
        stale: false,
        fixed: snap.ranked.fixed.clone(),
    };
    store(conn, &snap)?;
    Ok(out)
}
