//! Timers for thread state: wakes ended snoozes and fires due follow-up reminders.
//! [`run_worker`] ticks every 30 s; [`tick`] is the testable step.

use std::time::Duration;

use crate::db::now_unix;
use crate::db::thread_state;
use crate::db::workflow::merge_ops;
use crate::web::AppState;
use crate::web::workflow_routes::{notify, push_ops};

const INTERVAL: Duration = Duration::from_secs(30);

/// UTC epoch day of the last `delete_due` run (in memory: runs at start, then once a day).
static LAST_DELETE_DAY: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(i64::MIN);

/// UTC epoch day of the last `expire_due` run (same rhythm as `LAST_DELETE_DAY`).
static LAST_EXPIRE_DAY: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(i64::MIN);

/// Run [`tick`] forever (spawned next to the outbox worker).
pub async fn run_worker(state: AppState) {
    loop {
        let now = now_unix();
        tick(&state, now).await;
        let day = now.div_euclid(86_400);
        if LAST_DELETE_DAY.load(std::sync::atomic::Ordering::Relaxed) != day
            && delete_due(&state, now).await.is_ok()
        {
            LAST_DELETE_DAY.store(day, std::sync::atomic::Ordering::Relaxed);
        }
        if LAST_EXPIRE_DAY.load(std::sync::atomic::Ordering::Relaxed) != day
            && expire_due(&state, now).await.is_ok()
        {
            LAST_EXPIRE_DAY.store(day, std::sync::atomic::Ordering::Relaxed);
        }
        tokio::time::sleep(INTERVAL).await;
    }
}

/// Handle everything due at `now`. Returns the number of threads that changed.
pub async fn tick(state: &AppState, now: i64) -> usize {
    let cfg = std::sync::Arc::clone(&state.cfg);
    let res = state
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            crate::db::rule_runs::prune_if_due(&tx, now)?;
            crate::db::triage_log::prune_if_due(&tx, now)?;
            let mut changed = Vec::new();
            let mut ops = Vec::new();
            for id in thread_state::due_snoozes(&tx, now)? {
                if let Some(o) = thread_state::wake(&tx, id, true)? {
                    changed.push(id);
                    ops.extend(o);
                }
            }
            for id in thread_state::due_reminders(&tx, now)? {
                if let Some(o) = thread_state::fire_reminder(&tx, &cfg, id)? {
                    changed.push(id);
                    ops.extend(o);
                }
            }
            // Gmail rows in the same transaction: a failed insert leaves everything due for the
            // next tick.
            let ops = merge_ops(ops);
            let any = !ops.is_empty();
            push_ops(&tx, ops)?;
            tx.commit()?;
            Ok((changed, any))
        })
        .await;
    match res {
        Ok((changed, any)) => {
            if any {
                let _ = state.imap_tx.try_send(crate::imap::ImapCommand::Wake);
            }
            notify(state, &changed);
            changed.len()
        }
        Err(e) => {
            tracing::warn!(error = %e, "thread timers failed");
            0
        }
    }
}

/// Trash every thread whose `Delete/<date>` label is today or earlier (UTC) and carried by every
/// message; the usual commit path (undo window, then Gmail Trash) takes over. A thread with a
/// message without the label (mail that came after the schedule) is kept and its schedule
/// labels are dropped. Returns the trashed thread ids.
pub async fn delete_due(state: &AppState, now: i64) -> Result<Vec<i64>, crate::db::DbError> {
    let today = now.div_euclid(86_400);
    let res = state
        .db
        .call(move |c| {
            use crate::workflow::delete_after as da;
            let tx = c.transaction()?;
            let c = &tx;
            let mut ids = Vec::new();
            let mut ops = Vec::new();
            let mut stmt = c.prepare(
                "SELECT DISTINCT tl.gm_thrid, tl.label FROM thread_labels tl
                 JOIN threads t ON t.gm_thrid = tl.gm_thrid
                 WHERE tl.label LIKE 'Delete/%' AND t.trashed_at IS NULL",
            )?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
                .collect::<Result<Vec<_>, _>>()?;
            drop(stmt);
            let mut kept = Vec::new();
            for (id, label) in rows {
                if !crate::workflow::delete_after::parse(&label).is_some_and(|d| d <= today)
                    || ids.contains(&id)
                    || kept.contains(&id)
                {
                    continue;
                }
                // Only mail the owner scheduled: a message that arrived later (a reply) does
                // not carry the label, and a trash would take it along. Keep the thread and
                // drop its schedule instead.
                let scheduled = all_carry(c, id, &label)?;
                if !scheduled {
                    tracing::info!(gm_thrid = id, "scheduled delete skipped: newer mail");
                    kept.push(id);
                }
                if !scheduled || crate::db::triage_log::trash(c, id, "expire", &[])? {
                    if scheduled {
                        ids.push(id);
                    }
                    // Drop the schedule labels (locally + Gmail) so a restore is not trashed again.
                    let e = crate::workflow::smart::Effects {
                        remove_labels: crate::db::workflow::thread_labels(c, id)?
                            .into_iter()
                            .filter(|l| da::is_schedule_label(l))
                            .collect(),
                        ..Default::default()
                    };
                    if let Some(a) = crate::db::workflow::apply_effects(c, id, &e)? {
                        ops.extend(a.ops);
                    }
                }
            }
            let ops = merge_ops(ops);
            let any = !ops.is_empty();
            push_ops(c, ops)?;
            tx.commit()?;
            Ok((ids, kept, any))
        })
        .await;
    match res {
        Ok((ids, kept, any)) => {
            if any {
                let _ = state.imap_tx.try_send(crate::imap::ImapCommand::Wake);
            }
            for &id in &ids {
                crate::trash::schedule(state, id);
            }
            notify(state, &ids);
            notify(state, &kept);
            Ok(ids)
        }
        Err(e) => {
            tracing::warn!(error = %e, "scheduled deletion failed");
            Err(e)
        }
    }
}

/// Every message of the thread carries `label` (Gmail labels are per message).
fn all_carry(c: &rusqlite::Connection, gm_thrid: i64, label: &str) -> rusqlite::Result<bool> {
    let mut stmt = c.prepare_cached("SELECT labels_json FROM messages WHERE gm_thrid = ?1")?;
    let rows = stmt
        .query_map([gm_thrid], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(!rows.is_empty()
        && rows.iter().all(|j| {
            serde_json::from_str::<Vec<String>>(j).is_ok_and(|v| v.iter().any(|l| l == label))
        }))
}

/// Zero plan F4: unread Feed / Records threads past their prefs' age go to Done (`via = expire`),
/// Gmail rows queued in the same transaction. Returns the moved thread ids.
pub async fn expire_due(state: &AppState, now: i64) -> Result<Vec<i64>, crate::db::DbError> {
    let me = crate::web::routes::my_addrs(state);
    let res = state
        .db
        .call(move |c| {
            let p = crate::db::prefs::load(c)?;
            let days = |s: &str| s.parse::<i64>().unwrap_or(0);
            let (feed, records) = (days(&p.feed_expire_days), days(&p.records_expire_days));
            if feed <= 0 && records <= 0 {
                return Ok(Vec::new());
            }
            let tx = c.transaction()?;
            let ids = crate::db::expire::expire_feed(&tx, now, feed, records, &me)?;
            tx.commit()?;
            Ok(ids)
        })
        .await;
    match res {
        Ok(ids) => {
            if !ids.is_empty() {
                let _ = state.imap_tx.try_send(crate::imap::ImapCommand::Wake);
                notify(state, &ids);
            }
            Ok(ids)
        }
        Err(e) => {
            tracing::warn!(error = %e, "feed expiry failed");
            Err(e)
        }
    }
}
