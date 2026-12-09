//! Delete: a trashed thread disappears from every list at once; after the undo window
//! (`[workflow] trash_delay_secs`) it is moved to Gmail's Trash (`ImapCommand::MoveOut`)
//! and deleted locally. A failed or unavailable move keeps the thread trashed; the
//! sweeper retries it (at startup, then every [`SWEEP_EVERY`]). Report spam takes the same
//! path into Gmail's Spam (`threads.trash_dest`).

use std::time::Duration;

use tokio::sync::{mpsc, oneshot};

use crate::db::{delete_log, now_unix, trash};
use crate::imap::{IMAP_OFFLINE, ImapCommand, MoveDest};
use crate::web::{AppState, UiEvent};

/// How often the sweeper retries trashed threads whose move did not happen.
pub const SWEEP_EVERY: Duration = Duration::from_secs(60);
/// How long a commit waits for the IMAP worker.
const IMAP_WAIT: Duration = Duration::from_secs(60);

fn delay(s: &AppState) -> i64 {
    s.cfg.workflow.trash_delay_secs as i64
}

/// My addresses (identities and the Gmail account).
fn own_addrs(s: &AppState) -> Vec<String> {
    let mut me: Vec<String> = s.cfg.identities.iter().map(|i| i.email.clone()).collect();
    me.push(s.cfg.gmail.username.clone());
    me
}

/// Commit `gm_thrid` once the undo window has passed (spawned by the trash route).
pub fn schedule(s: &AppState, gm_thrid: i64) {
    let s = s.clone();
    let wait = Duration::from_secs(s.cfg.workflow.trash_delay_secs);
    tokio::spawn(async move {
        tokio::time::sleep(wait).await;
        if let Err(e) = commit(&s, gm_thrid).await {
            tracing::warn!(gm_thrid, error = %e, "moving thread to Gmail Trash failed; will retry");
        }
    });
}

/// Why a commit failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommitError {
    /// IMAP offline, worker gone or not answering, database failing: every other thread
    /// would fail the same way.
    Unavailable(String),
    /// The IMAP channel was full: the write-ahead move row and the claim stay, the worker was
    /// nudged and the next sweep finishes the move (it is idempotent). Nobody waited.
    Queued(String),
    /// This thread's move failed (the next one may still work).
    Failed(String),
}

impl std::fmt::Display for CommitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CommitError::Unavailable(e) | CommitError::Queued(e) | CommitError::Failed(e) => {
                f.write_str(e)
            }
        }
    }
}

fn unavailable(e: impl ToString) -> CommitError {
    CommitError::Unavailable(e.to_string())
}

/// Move a due trashed thread to Gmail's Trash, then delete the moved messages locally.
/// `Ok(false)` when it is not due (undone, gone, or still inside the undo window).
pub async fn commit(s: &AppState, gm_thrid: i64) -> Result<bool, CommitError> {
    let d = delay(s);
    let claimed =
        s.db.call(move |c| {
            Ok(match trash::claim(c, gm_thrid, d, now_unix())? {
                Some(uids) => Some((uids, trash::dest(c, gm_thrid)?)),
                None => None,
            })
        })
        .await
        .map_err(unavailable)?;
    let Some((uids, dest)) = claimed else {
        return Ok(false);
    };
    let res = move_out(s, gm_thrid, uids.clone(), dest).await;
    match res {
        Ok(()) => {
            // Delete history for proposals (v16): Trash only, never Spam; before the purge.
            let me = own_addrs(s);
            let log = dest == MoveDest::Trash;
            // Only the claimed messages: a reply ingested meanwhile is still in All Mail.
            s.db.call(move |c| {
                // Best effort: the Gmail move already happened, the purge must run.
                if log && let Err(e) = delete_log::record(c, gm_thrid, &me, now_unix()) {
                    tracing::warn!(gm_thrid, error = %e, "delete history not recorded");
                }
                trash::purge(c, gm_thrid, &uids)
            })
            .await
            .map_err(unavailable)?;
            let _ = s.ui_tx.send(UiEvent::ThreadUpdated { gm_thrid });
            Ok(true)
        }
        // Keep the claim (no undo racing the pending move) and the row.
        Err(e @ CommitError::Queued(_)) => Err(e),
        Err(e) => {
            let _ = s.db.call(move |c| trash::release(c, gm_thrid)).await;
            Err(e)
        }
    }
}

async fn move_out(
    s: &AppState,
    gm_thrid: i64,
    uids: Vec<u32>,
    dest: MoveDest,
) -> Result<(), CommitError> {
    // Write-ahead row (fix WP-4): the move survives a full channel, offline time and a
    // restart; the worker drops it once Gmail answered.
    let job = crate::db::imap_jobs::Job::MoveOut {
        gm_thrid,
        uids: uids.clone(),
        dest,
    };
    let stored = match s
        .db
        .call(move |c| crate::db::imap_jobs::put(c, &job, None, now_unix()))
        .await
    {
        Ok(_) => true,
        Err(e) => {
            tracing::warn!(gm_thrid, error = %e, "MoveOut row not stored; channel only");
            false
        }
    };
    let (ack, rx) = oneshot::channel();
    let cmd = ImapCommand::MoveOut {
        gm_thrid,
        uids,
        dest,
        ack,
    };
    if stored {
        match s.imap_tx.try_send(cmd) {
            Ok(()) => {}
            Err(mpsc::error::TrySendError::Full(_)) => {
                // Do not wait behind a full channel: the row is durable; nudge the worker.
                let _ = s.imap_tx.try_send(ImapCommand::Wake);
                return Err(CommitError::Queued("imap channel full; move queued".into()));
            }
            Err(mpsc::error::TrySendError::Closed(_)) => {
                return Err(unavailable("imap worker gone"));
            }
        }
    } else {
        s.imap_tx
            .send(cmd)
            .await
            .map_err(|_| unavailable("imap worker gone"))?;
    }
    match tokio::time::timeout(IMAP_WAIT, rx).await {
        Ok(Ok(Ok(()))) => Ok(()),
        Ok(Ok(Err(e))) if e == IMAP_OFFLINE => Err(CommitError::Unavailable(e)),
        Ok(Ok(Err(e))) => Err(CommitError::Failed(e)),
        Ok(Err(_)) => Err(unavailable("imap worker dropped the request")),
        Err(_) => Err(unavailable("imap request timed out")),
    }
}

/// Commit every due trashed thread. Returns how many were moved to Gmail's Trash.
pub async fn sweep(s: &AppState) -> usize {
    let d = delay(s);
    let ids = match s.db.call(move |c| trash::due(c, d, now_unix())).await {
        Ok(ids) => ids,
        Err(e) => {
            tracing::error!(error = %e, "listing trashed threads failed");
            return 0;
        }
    };
    let mut done = 0;
    for id in ids {
        match commit(s, id).await {
            Ok(true) => done += 1,
            Ok(false) => {}
            Err(e) => {
                tracing::warn!(gm_thrid = id, error = %e, "moving thread to Gmail Trash failed; will retry");
                // Offline: the rest would fail the same way. A per-thread failure must not
                // block the threads after it (`due` is oldest first).
                if matches!(e, CommitError::Unavailable(_) | CommitError::Queued(_)) {
                    break;
                }
            }
        }
    }
    done
}

/// Background task: sweep shortly after startup (once IMAP had time to connect), then
/// every [`SWEEP_EVERY`].
pub async fn run_sweeper(s: AppState) {
    tokio::time::sleep(Duration::from_secs(15)).await;
    loop {
        let n = sweep(&s).await;
        if n > 0 {
            tracing::info!(threads = n, "trashed threads moved to Gmail Trash");
        }
        tokio::time::sleep(SWEEP_EVERY).await;
    }
}
