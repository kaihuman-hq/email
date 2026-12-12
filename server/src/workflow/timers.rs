//! Timers for thread state: wakes ended snoozes and fires due follow-up reminders.
//! [`run_worker`] ticks every 30 s; [`tick`] is the testable step.

use std::time::Duration;

use crate::db::now_unix;
use crate::db::thread_state;
use crate::db::workflow::merge_ops;
use crate::web::AppState;
use crate::web::workflow_routes::{notify, push_ops};

const INTERVAL: Duration = Duration::from_secs(30);

/// Run [`tick`] forever (spawned next to the outbox worker).
pub async fn run_worker(state: AppState) {
    loop {
        tick(&state, now_unix()).await;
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
