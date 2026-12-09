//! Durable queue of Gmail mutations (migration 024, v20 WP-B).
//!
//! Every label / flag change meant for Gmail is a row here until Gmail answers OK, so a full
//! channel, a restart or a lost connection loses nothing. A tagged NO / BAD backs off
//! (`30 s * 4^tries`) and parks the row after [`MAX_TRIES`] (`last_error` kept; listed by
//! `GET /sync/problems`, retried or dropped there). The worker merges due rows with equal
//! add / remove sets into one UID-set STORE ([`merge_queue`]).

use std::collections::HashSet;
use std::sync::atomic::{AtomicI64, Ordering};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::DbResult;
use super::workflow::GmailOp;

/// Tries before a row is parked (kept with its error, no longer run on its own).
pub const MAX_TRIES: i64 = 5;

/// One queued mutation (`imap_queue.cmd`, serde JSON).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Op {
    /// `UID STORE ±X-GM-LABELS`. Empty `uids` with the row's `gm_thrid` = every stored
    /// message of that thread (resolved when run).
    Labels {
        uids: Vec<u32>,
        add: Vec<String>,
        remove: Vec<String>,
    },
    /// `UID STORE ±FLAGS` (e.g. `\Seen`).
    Flags {
        uids: Vec<u32>,
        add: Vec<String>,
        remove: Vec<String>,
    },
}

impl Op {
    pub fn uids(&self) -> &[u32] {
        match self {
            Op::Labels { uids, .. } | Op::Flags { uids, .. } => uids,
        }
    }

    fn uids_mut(&mut self) -> &mut Vec<u32> {
        match self {
            Op::Labels { uids, .. } | Op::Flags { uids, .. } => uids,
        }
    }

    /// Same kind and same add / remove sets: can share one STORE.
    fn same_change(&self, o: &Op) -> bool {
        match (self, o) {
            (
                Op::Labels { add, remove, .. },
                Op::Labels {
                    add: a2,
                    remove: r2,
                    ..
                },
            )
            | (
                Op::Flags { add, remove, .. },
                Op::Flags {
                    add: a2,
                    remove: r2,
                    ..
                },
            ) => add == a2 && remove == r2,
            _ => false,
        }
    }
}

/// Split a [`GmailOp`] into the row's thread and its [`Op`].
pub fn from_gmail_op(op: GmailOp) -> (Option<i64>, Op) {
    match op {
        GmailOp::Labels {
            gm_thrid,
            uids,
            add,
            remove,
        } => (gm_thrid, Op::Labels { uids, add, remove }),
        GmailOp::Flags { uids, add, remove } => (None, Op::Flags { uids, add, remove }),
    }
}

/// The [`GmailOp`] a queued op runs as.
pub fn to_gmail_op(gm_thrid: Option<i64>, op: Op) -> GmailOp {
    match op {
        Op::Labels { uids, add, remove } => GmailOp::Labels {
            gm_thrid,
            uids,
            add,
            remove,
        },
        Op::Flags { uids, add, remove } => GmailOp::Flags { uids, add, remove },
    }
}

/// One `imap_queue` row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Row {
    pub id: i64,
    pub gm_thrid: Option<i64>,
    pub op: Op,
    pub tries: i64,
    pub next_at: i64,
    pub last_error: Option<String>,
    pub created_at: i64,
}

/// Seconds to wait after the `tries`-th failure: `30 s * 4^tries`.
pub fn backoff_secs(tries: i64) -> i64 {
    30i64.saturating_mul(4i64.saturating_pow(tries.clamp(0, 20) as u32))
}

/// Insert one mutation (due now). Returns the row id.
pub fn push(conn: &Connection, gm_thrid: Option<i64>, op: &Op, now: i64) -> DbResult<i64> {
    let cmd = serde_json::to_string(op)?;
    conn.execute(
        "INSERT INTO imap_queue (gm_thrid, cmd, created_at) VALUES (?1, ?2, ?3)",
        params![gm_thrid, cmd, now],
    )?;
    Ok(conn.last_insert_rowid())
}

/// [`push`] for a [`GmailOp`].
pub fn push_gmail_op(conn: &Connection, op: GmailOp, now: i64) -> DbResult<i64> {
    let (t, op) = from_gmail_op(op);
    push(conn, t, &op, now)
}

const COLS: &str = "id, gm_thrid, cmd, tries, next_at, last_error, created_at";

fn read_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<(Row, String)> {
    Ok((
        Row {
            id: r.get(0)?,
            gm_thrid: r.get(1)?,
            op: Op::Flags {
                uids: Vec::new(),
                add: Vec::new(),
                remove: Vec::new(),
            },
            tries: r.get(3)?,
            next_at: r.get(4)?,
            last_error: r.get(5)?,
            created_at: r.get(6)?,
        },
        r.get(2)?,
    ))
}

fn rows(conn: &Connection, sql: &str, p: impl rusqlite::Params) -> DbResult<Vec<Row>> {
    let raw = conn
        .prepare(sql)?
        .query_map(p, read_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut out = Vec::with_capacity(raw.len());
    for (mut row, cmd) in raw {
        match serde_json::from_str(&cmd) {
            Ok(op) => {
                row.op = op;
                out.push(row);
            }
            // Unreadable (written by a newer version): parked, listed as an empty change so
            // `/sync/problems` can drop it; never due.
            Err(e) => {
                tracing::warn!(id = row.id, error = %e, "imap_queue row unreadable; parked");
                conn.execute(
                    "UPDATE imap_queue SET tries = ?2, last_error = ?3 WHERE id = ?1",
                    params![row.id, MAX_TRIES, format!("unreadable: {e}")],
                )?;
                if row.tries < MAX_TRIES {
                    continue;
                }
                out.push(row);
            }
        }
    }
    Ok(out)
}

/// Rows due at `now` (not parked), oldest first, at most `limit`. A row waits while an older
/// row of its thread, or one of its kind touching any of its UIDs, is backing off (order survives a NO).
pub fn due(conn: &Connection, now: i64, limit: usize) -> DbResult<Vec<Row>> {
    rows(
        conn,
        &format!(
            "SELECT {COLS} FROM imap_queue q WHERE tries < ?1 AND next_at <= ?2
             AND NOT EXISTS (SELECT 1 FROM imap_queue b
               WHERE b.id < q.id AND b.tries > 0 AND b.tries < ?1 AND b.next_at > ?2
                 AND (b.gm_thrid = q.gm_thrid
                      OR (json_extract(b.cmd, '$.type') = json_extract(q.cmd, '$.type')
                          AND EXISTS (SELECT 1 FROM json_each(b.cmd, '$.uids') bu
                                 JOIN json_each(q.cmd, '$.uids') qu ON bu.value = qu.value))))
             ORDER BY id LIMIT ?3"
        ),
        params![MAX_TRIES, now, limit as i64],
    )
}

/// Earliest `next_at` of a row that is not parked (`None`: nothing waiting).
pub fn next_due_at(conn: &Connection) -> DbResult<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT MIN(next_at) FROM imap_queue WHERE tries < ?1",
            [MAX_TRIES],
            |r| r.get::<_, Option<i64>>(0),
        )
        .optional()?
        .flatten())
}

/// Delete rows Gmail accepted. A parked row older than an accepted row is dropped too when the
/// accepted one supersedes it (retrying it would undo the newer change): same kind, it covers
/// all the parked row's messages (labels: same thread, whole thread or a UID superset; flags:
/// UID superset) and touches every label / flag the parked row adds or removes.
pub fn done(conn: &Connection, ids: &[i64]) -> DbResult<()> {
    let mut parked_rows: Option<Vec<Row>> = None;
    let mut st = conn.prepare_cached("DELETE FROM imap_queue WHERE id = ?1")?;
    for &id in ids {
        let acc = rows(
            conn,
            &format!("SELECT {COLS} FROM imap_queue WHERE id = ?1"),
            [id],
        )?;
        if let Some(a) = acc.first() {
            let parked = match &mut parked_rows {
                Some(p) => p,
                None => parked_rows.insert(parked(conn)?),
            };
            parked.retain(|p| {
                if p.id < a.id && supersedes(a, p) {
                    let _ = conn.execute("DELETE FROM imap_queue WHERE id = ?1", [p.id]);
                    false
                } else {
                    true
                }
            });
        }
        if let Some(a) = acc.first() {
            note_star_store(conn, &a.op)?;
        }
        st.execute([id])?;
    }
    Ok(())
}

/// Unix time in milliseconds (star STORE stamps, flag-fetch start).
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// An accepted `\Flagged` STORE: Gmail now has that star state on those messages. Recorded
/// per message with the time, so a flag fetch started earlier cannot undo it.
fn note_star_store(conn: &Connection, op: &Op) -> DbResult<()> {
    let Op::Flags { uids, add, remove } = op else {
        return Ok(());
    };
    let star = |v: &[String]| v.iter().any(|f| f.eq_ignore_ascii_case("\\Flagged"));
    let on = match (star(add), star(remove)) {
        (true, _) => true,
        (false, true) => false,
        _ => return Ok(()),
    };
    let mut st =
        conn.prepare_cached("UPDATE messages SET flagged = ?2, star_at = ?3 WHERE imap_uid = ?1")?;
    let now = now_ms();
    for u in uids {
        st.execute(rusqlite::params![u, on, now])?;
    }
    Ok(())
}

/// `newer` (accepted) makes the parked row `old` pointless.
fn supersedes(newer: &Row, old: &Row) -> bool {
    let touched = |o: &Op| -> HashSet<String> {
        match o {
            Op::Labels { add, remove, .. } | Op::Flags { add, remove, .. } => {
                add.iter().chain(remove).cloned().collect()
            }
        }
    };
    let covers_msgs = match (&newer.op, &old.op) {
        (Op::Labels { uids: nu, .. }, Op::Labels { uids: ou, .. }) => {
            newer.gm_thrid.is_some()
                && newer.gm_thrid == old.gm_thrid
                && (nu.is_empty() || (!ou.is_empty() && ou.iter().all(|u| nu.contains(u))))
        }
        (Op::Flags { uids: nu, .. }, Op::Flags { uids: ou, .. }) => {
            !ou.is_empty() && ou.iter().all(|u| nu.contains(u))
        }
        _ => false,
    };
    covers_msgs && touched(&old.op).is_subset(&touched(&newer.op))
}

/// Count a NO / BAD for `ids`: `tries += 1`, `next_at = now + backoff`, error kept.
pub fn failed(conn: &Connection, ids: &[i64], err: &str, now: i64) -> DbResult<()> {
    let mut get = conn.prepare_cached("SELECT tries FROM imap_queue WHERE id = ?1")?;
    let mut set = conn.prepare_cached(
        "UPDATE imap_queue SET tries = ?2, next_at = ?3, last_error = ?4 WHERE id = ?1",
    )?;
    for id in ids {
        let Some(tries) = get.query_row([id], |r| r.get::<_, i64>(0)).optional()? else {
            continue;
        };
        let t = tries + 1;
        set.execute(params![id, t, now + backoff_secs(t), err])?;
    }
    Ok(())
}

/// Parked rows (failed [`MAX_TRIES`] times), oldest first.
pub fn parked(conn: &Connection) -> DbResult<Vec<Row>> {
    rows(
        conn,
        &format!("SELECT {COLS} FROM imap_queue WHERE tries >= ?1 ORDER BY id"),
        [MAX_TRIES],
    )
}

/// Number of parked rows (sidebar "Sync problems").
pub fn count_parked(conn: &Connection) -> DbResult<i64> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM imap_queue WHERE tries >= ?1",
        [MAX_TRIES],
        |r| r.get(0),
    )?)
}

/// Label / flag changes the worker could not store in this table (insert failed in `absorb`)
/// and runs from memory only: lost on restart, so they count as sync problems.
static MEMORY_ONLY: AtomicI64 = AtomicI64::new(0);

/// `n` changes are held in memory only (their `imap_queue` insert failed).
pub fn note_memory_only(n: i64) {
    MEMORY_ONLY.fetch_add(n.max(0), Ordering::Relaxed);
}

/// `n` memory-only changes are settled: accepted by Gmail, refused (NO / BAD) or dropped
/// while offline. Never below zero.
pub fn memory_only_done(n: i64) {
    let _ = MEMORY_ONLY.try_update(Ordering::Relaxed, Ordering::Relaxed, |v| {
        Some(settled(v, n))
    });
}

/// `v` memory-only changes minus `n` settled ones, floored at zero.
fn settled(v: i64, n: i64) -> i64 {
    v.saturating_sub(n.max(0)).max(0)
}

/// Changes held in memory only (insert into this table failed) and not yet settled (accepted,
/// refused or dropped offline).
pub fn absorb_failures() -> i64 {
    MEMORY_ONLY.load(Ordering::Relaxed)
}

/// "Sync problems" count: parked rows plus memory-only changes ([`absorb_failures`]).
pub fn count_problems(conn: &Connection) -> DbResult<i64> {
    Ok(count_parked(conn)? + absorb_failures())
}

/// Rows not yet sent (parked included).
pub fn count(conn: &Connection) -> DbResult<i64> {
    Ok(conn.query_row("SELECT COUNT(*) FROM imap_queue", [], |r| r.get(0))?)
}

/// Make a row due now with a fresh try budget. `false` when it does not exist.
pub fn retry(conn: &Connection, id: i64) -> DbResult<bool> {
    Ok(conn.execute(
        "UPDATE imap_queue SET tries = 0, next_at = 0 WHERE id = ?1",
        [id],
    )? > 0)
}

/// Remove a row without sending it. `false` when it does not exist.
pub fn drop_row(conn: &Connection, id: i64) -> DbResult<bool> {
    Ok(conn.execute("DELETE FROM imap_queue WHERE id = ?1", [id])? > 0)
}

/// Threads with a label change still queued (their local container is newer than the labels
/// Gmail reports; `refresh` must not move them back). Parked rows do not count: Gmail-side
/// moves of such a thread apply again.
pub fn queued_label_threads(conn: &Connection) -> DbResult<HashSet<i64>> {
    Ok(conn
        .prepare(
            "SELECT DISTINCT gm_thrid FROM imap_queue
             WHERE gm_thrid IS NOT NULL AND json_extract(cmd, '$.type') = 'labels'
               AND tries < ?1",
        )?
        .query_map([MAX_TRIES], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

/// Rows merged into one STORE pair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Batch {
    /// Row ids (deleted together on OK).
    pub ids: Vec<i64>,
    /// The thread when all rows share one, else `None`.
    pub gm_thrid: Option<i64>,
    /// UIDs sorted and deduplicated.
    pub op: Op,
}

impl Batch {
    fn touches(&self, threads: &[i64], r: &Row) -> bool {
        r.gm_thrid.is_some_and(|t| threads.contains(&t))
            || r.op.uids().iter().any(|u| self.op.uids().contains(u))
    }
}

/// Merge rows (id order) into batches: a row joins the latest batch with the same change when
/// no batch after that one touches its thread or UIDs, so per-thread order is kept and opposite
/// ops on one thread never merge across each other. Rows with no UIDs (whole thread, not yet
/// resolved) stay alone. Pure.
pub fn merge_queue(rows: &[Row]) -> Vec<Batch> {
    let mut out: Vec<(Batch, Vec<i64>)> = Vec::new();
    for r in rows {
        let target = if r.op.uids().is_empty() {
            None
        } else {
            out.iter()
                .rposition(|(b, _)| !b.op.uids().is_empty() && b.op.same_change(&r.op))
                .filter(|&j| out[j + 1..].iter().all(|(b, t)| !b.touches(t, r)))
        };
        match target {
            Some(j) => {
                let (b, threads) = &mut out[j];
                b.ids.push(r.id);
                b.op.uids_mut().extend_from_slice(r.op.uids());
                if b.gm_thrid != r.gm_thrid {
                    b.gm_thrid = None;
                }
                if let Some(t) = r.gm_thrid
                    && !threads.contains(&t)
                {
                    threads.push(t);
                }
            }
            None => out.push((
                Batch {
                    ids: vec![r.id],
                    gm_thrid: r.gm_thrid,
                    op: r.op.clone(),
                },
                r.gm_thrid.into_iter().collect(),
            )),
        }
    }
    out.into_iter()
        .map(|(mut b, _)| {
            let u = b.op.uids_mut();
            u.sort_unstable();
            u.dedup();
            b
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;

    fn lab(id: i64, t: i64, uids: &[u32], add: &[&str], remove: &[&str]) -> Row {
        Row {
            id,
            gm_thrid: Some(t),
            op: Op::Labels {
                uids: uids.to_vec(),
                add: add.iter().map(|s| s.to_string()).collect(),
                remove: remove.iter().map(|s| s.to_string()).collect(),
            },
            tries: 0,
            next_at: 0,
            last_error: None,
            created_at: 0,
        }
    }

    #[test]
    fn equal_label_deltas_merge_into_one_uid_set() {
        let rows: Vec<Row> = (1..=200)
            .map(|i| {
                lab(
                    i,
                    1000 + i,
                    &[i as u32 * 2, i as u32 * 2 + 1],
                    &["c/done"],
                    &["\\Inbox"],
                )
            })
            .collect();
        let b = merge_queue(&rows);
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].ids.len(), 200);
        assert_eq!(b[0].op.uids().len(), 400);
        assert_eq!(b[0].gm_thrid, None);
        assert!(b[0].op.uids().windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn opposite_ops_on_one_thread_do_not_merge_across_each_other() {
        let rows = vec![
            lab(1, 7, &[1], &["X"], &[]),
            lab(2, 7, &[1], &[], &["X"]),
            lab(3, 7, &[1], &["X"], &[]),
        ];
        let b = merge_queue(&rows);
        assert_eq!(
            b.iter().map(|b| b.ids.clone()).collect::<Vec<_>>(),
            vec![vec![1], vec![2], vec![3]]
        );
    }

    #[test]
    fn order_per_thread_is_kept_and_unrelated_rows_merge() {
        let rows = vec![
            lab(1, 7, &[1], &["X"], &[]),
            lab(2, 8, &[2], &[], &["X"]),
            lab(3, 9, &[3], &["X"], &[]),
            lab(4, 8, &[2], &["X"], &[]),
        ];
        let b = merge_queue(&rows);
        // 3 joins 1 (thread 9 untouched by 2); 4 cannot jump over 2 (same thread).
        assert_eq!(
            b.iter().map(|b| b.ids.clone()).collect::<Vec<_>>(),
            vec![vec![1, 3], vec![2], vec![4]]
        );
        assert_eq!(b[1].gm_thrid, Some(8));
    }

    #[test]
    fn flags_and_labels_and_whole_thread_rows_stay_apart() {
        let mut f = lab(2, 7, &[1], &["X"], &[]);
        f.op = Op::Flags {
            uids: vec![5],
            add: vec!["X".into()],
            remove: vec![],
        };
        f.gm_thrid = None;
        let rows = vec![
            lab(1, 7, &[1], &["X"], &[]),
            f,
            lab(3, 9, &[], &["X"], &[]),
            lab(4, 10, &[4], &["X"], &[]),
        ];
        let b = merge_queue(&rows);
        assert_eq!(
            b.iter().map(|b| b.ids.clone()).collect::<Vec<_>>(),
            vec![vec![1, 4], vec![2], vec![3]]
        );
    }

    #[test]
    fn backoff_schedule() {
        assert_eq!(
            (1..=5).map(backoff_secs).collect::<Vec<_>>(),
            vec![120, 480, 1920, 7680, 30720]
        );
    }

    #[test]
    fn queue_round_trip_failures_park_and_retry_or_drop() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let op = Op::Labels {
                uids: vec![3],
                add: vec!["c/done".into()],
                remove: vec![],
            };
            let a = push(c, Some(7), &op, 100)?;
            let b = push_gmail_op(
                c,
                GmailOp::Flags {
                    uids: vec![4],
                    add: vec!["\\Seen".into()],
                    remove: vec![],
                },
                100,
            )?;
            assert_eq!(
                due(c, 100, 10)?.iter().map(|r| r.id).collect::<Vec<_>>(),
                vec![a, b]
            );
            assert_eq!(queued_label_threads(c)?, HashSet::from([7]));
            for n in 1..=MAX_TRIES {
                failed(c, &[a], "NO bad label", 1000)?;
                assert_eq!(count_parked(c)?, i64::from(n == MAX_TRIES));
            }
            let row = &parked(c)?[0];
            assert_eq!((row.id, row.tries), (a, MAX_TRIES));
            assert_eq!(row.last_error.as_deref(), Some("NO bad label"));
            assert_eq!(row.op, op);
            // Parked rows are never due; the flag row still is.
            assert_eq!(due(c, i64::MAX, 10)?.len(), 1);
            assert!(retry(c, a)?);
            assert_eq!(due(c, 0, 10)?[0].id, a);
            done(c, &[b])?;
            assert!(drop_row(c, a)?);
            assert!(!drop_row(c, a)?);
            assert_eq!(count(c)?, 0);
            assert_eq!(next_due_at(c)?, None);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn a_backed_off_row_holds_back_later_rows_of_its_thread() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let op = |u: u32, l: &str| Op::Labels {
                uids: vec![u],
                add: vec![l.into()],
                remove: vec![],
            };
            let a = push(c, Some(7), &op(1, "A"), 0)?;
            let b = push(c, Some(7), &op(1, "B"), 0)?;
            let other = push(c, Some(8), &op(2, "A"), 0)?;
            failed(c, &[a], "NO", 100)?;
            let ids = |v: Vec<Row>| v.into_iter().map(|r| r.id).collect::<Vec<_>>();
            assert_eq!(ids(due(c, 100, 10)?), vec![other]);
            assert_eq!(ids(due(c, 100 + backoff_secs(1), 10)?), vec![a, b, other]);
            // Parked: no longer holds the thread, no longer in the skip set.
            for _ in 1..MAX_TRIES {
                failed(c, &[a], "NO", 100)?;
            }
            assert_eq!(ids(due(c, 100, 10)?), vec![b, other]);
            assert_eq!(queued_label_threads(c)?, HashSet::from([7, 8]));
            // A newer change of another label does not drop the parked one (it is not covered).
            done(c, &[b])?;
            assert_eq!(count_parked(c)?, 1);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn unreadable_rows_are_parked_not_due() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            c.execute(
                "INSERT INTO imap_queue (gm_thrid, cmd, created_at) VALUES (1, '{\"type\":\"zap\"}', 0)",
                [],
            )?;
            assert!(due(c, 0, 10)?.is_empty());
            assert_eq!(next_due_at(c)?, None);
            let p = parked(c)?;
            assert_eq!(p.len(), 1);
            assert!(p[0].last_error.as_deref().unwrap().starts_with("unreadable"));
            assert!(drop_row(c, p[0].id)?);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn first_failure_waits_two_minutes() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let id = push_gmail_op(
                c,
                GmailOp::Flags {
                    uids: vec![4],
                    add: vec!["\\Seen".into()],
                    remove: vec![],
                },
                0,
            )?;
            failed(c, &[id], "NO", 1000)?;
            assert!(due(c, 1119, 10)?.is_empty());
            assert_eq!(due(c, 1120, 10)?.len(), 1);
            assert_eq!(next_due_at(c)?, Some(1120));
            Ok(())
        })
        .unwrap();
    }

    fn labels(uids: &[u32], add: &[&str], remove: &[&str]) -> Op {
        Op::Labels {
            uids: uids.to_vec(),
            add: add.iter().map(|s| s.to_string()).collect(),
            remove: remove.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn park(c: &Connection, id: i64) {
        for _ in 0..MAX_TRIES {
            failed(c, &[id], "NO", 0).unwrap();
        }
    }

    #[test]
    fn accepted_row_drops_only_parked_rows_it_covers() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            // Parked move; a new message's own label row on the thread must not drop it.
            let mv = push(
                c,
                Some(7),
                &labels(&[], &["c/feed"], &["c/needs-answer"]),
                0,
            )?;
            park(c, mv);
            let one = push(c, Some(7), &labels(&[9], &["c/feed"], &[]), 0)?;
            done(c, &[one])?;
            assert_eq!(count_parked(c)?, 1, "partial change keeps the parked row");
            // A later whole-thread move touching both labels supersedes it.
            let mv2 = push(
                c,
                Some(7),
                &labels(&[], &["c/done"], &["c/feed", "c/needs-answer"]),
                0,
            )?;
            done(c, &[mv2])?;
            assert_eq!(count_parked(c)?, 0);
            // Flags: a later -\Seen on the same UIDs supersedes a parked +\Seen.
            let seen = Op::Flags {
                uids: vec![3, 4],
                add: vec!["\\Seen".into()],
                remove: vec![],
            };
            let p = push(c, Some(8), &seen, 0)?;
            park(c, p);
            let other = Op::Flags {
                uids: vec![3],
                add: vec![],
                remove: vec!["\\Seen".into()],
            };
            let o = push(c, Some(8), &other, 0)?;
            done(c, &[o])?;
            assert_eq!(count_parked(c)?, 1, "uid 4 not covered");
            let all = Op::Flags {
                uids: vec![3, 4],
                add: vec![],
                remove: vec!["\\Seen".into()],
            };
            let a = push(c, Some(8), &all, 0)?;
            done(c, &[a])?;
            assert_eq!(count_parked(c)?, 0);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn backed_off_flags_row_holds_back_later_rows_on_its_uids() {
        let db = Db::open_in_memory().unwrap();
        db.with_conn(|c| {
            let seen = Op::Flags {
                uids: vec![5],
                add: vec!["\\Seen".into()],
                remove: vec![],
            };
            let unseen = Op::Flags {
                uids: vec![5],
                add: vec![],
                remove: vec!["\\Seen".into()],
            };
            let other = Op::Flags {
                uids: vec![6],
                add: vec![],
                remove: vec!["\\Seen".into()],
            };
            let a = push(c, None, &seen, 0)?;
            push(c, None, &unseen, 0)?;
            let o = push(c, None, &other, 0)?;
            failed(c, &[a], "NO", 0)?;
            let ids: Vec<i64> = due(c, 1, 10)?.into_iter().map(|r| r.id).collect();
            assert_eq!(ids, vec![o]);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn settled_memory_only_changes_never_go_below_zero() {
        assert_eq!(settled(3, 1), 2);
        assert_eq!(settled(1, 1), 0);
        assert_eq!(settled(0, 1), 0, "a settle without a note stays at zero");
        assert_eq!(settled(2, 5), 0);
        assert_eq!(settled(2, -1), 2, "negative counts are ignored");
    }
}
