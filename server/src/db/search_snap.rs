//! Search result snapshots (fix2): page 1 ranks the results once and keeps the ordered thread ids
//! in process memory; tails (`/search?q=&snap=<key>&n=<position>`) read the next ids from it, so
//! new mail and own removals never shift a page (`best` rank depends on the time and on corpus
//! statistics, so re-ranking per page could repeat or skip rows). A missing snapshot (restart,
//! evicted, other query) is ranked again. A snapshot that was cut at its size grows on demand;
//! threads ranked anew then are appended when they are not in it yet.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use rusqlite::Connection;

use super::DbResult;
use super::search::{self, Ranked};
use super::search_query::Query;
use super::threads::SearchHit;

/// Snapshots kept (oldest dropped first).
const KEEP: usize = 16;
const TTL: Duration = Duration::from_secs(30 * 60);
/// Thread ids ranked for a new snapshot (at least the first page and one more).
pub const FIRST: i64 = 200;

#[derive(Clone)]
struct Snap {
    key: String,
    q: String,
    now: i64,
    ranked: Ranked,
    /// The ranking stopped at its limit: more threads may follow.
    cut: bool,
    at: Instant,
}

static SNAPS: Mutex<Vec<Snap>> = Mutex::new(Vec::new());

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

fn lock() -> std::sync::MutexGuard<'static, Vec<Snap>> {
    SNAPS.lock().unwrap_or_else(|e| e.into_inner())
}

fn find(key: &str, q: &str) -> Option<Snap> {
    let mut v = lock();
    v.retain(|s| s.at.elapsed() < TTL);
    v.iter().find(|s| s.key == key && s.q == q).cloned()
}

fn store(s: Snap) {
    let mut v = lock();
    v.retain(|x| x.key != s.key && x.at.elapsed() < TTL);
    if v.len() >= KEEP {
        v.remove(0);
    }
    v.push(s);
}

/// One page of results.
pub struct Page {
    pub hits: Vec<SearchHit>,
    pub step: u8,
    /// Snapshot key for the next tail.
    pub key: String,
    /// More ids follow position `n + size`.
    pub more: bool,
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
    let mut snap = match find(key, raw) {
        Some(s) => s,
        None => {
            let limit = FIRST.max(end + 1);
            let ranked = search::rank(conn, q, me, now, limit)?;
            Snap {
                key: new_key(),
                q: raw.to_string(),
                now,
                cut: ranked.ids.len() as i64 >= limit,
                ranked,
                at: Instant::now(),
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
    };
    snap.at = Instant::now();
    store(snap);
    Ok(out)
}
