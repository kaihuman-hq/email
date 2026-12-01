//! Delete: a trashed thread disappears from every list at once; after the undo window
//! (`[workflow] trash_delay_secs`) it is moved to Gmail's Trash (`ImapCommand::MoveOut`)
//! and deleted locally. A failed or unavailable move keeps the thread trashed; the
//! sweeper retries it (at startup, then every [`SWEEP_EVERY`]). Report spam takes the same
//! path into Gmail's Spam (`threads.trash_dest`).

use std::time::Duration;

use tokio::sync::oneshot;

use crate::db::{now_unix, trash};
use crate::imap::{ImapCommand, MoveDest};
use crate::web::{AppState, UiEvent};

/// How often the sweeper retries trashed threads whose move did not happen.
pub const SWEEP_EVERY: Duration = Duration::from_secs(60);
/// How long a commit waits for the IMAP worker.
const IMAP_WAIT: Duration = Duration::from_secs(60);

fn delay(s: &AppState) -> i64 {
    s.cfg.workflow.trash_delay_secs as i64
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

/// Move a due trashed thread to Gmail's Trash, then delete it locally. `Ok(false)` when
/// it is not due (undone, gone, or still inside the undo window).
pub async fn commit(s: &AppState, gm_thrid: i64) -> Result<bool, String> {
    let d = delay(s);
    let claimed =
        s.db.call(move |c| {
            Ok(match trash::claim(c, gm_thrid, d, now_unix())? {
                Some(uids) => Some((uids, trash::dest(c, gm_thrid)?)),
                None => None,
            })
        })
        .await
        .map_err(|e| e.to_string())?;
    let Some((uids, dest)) = claimed else {
        return Ok(false);
    };
    let res = move_out(s, gm_thrid, uids, dest).await;
    match res {
        Ok(()) => {
            s.db.call(move |c| trash::purge(c, gm_thrid))
                .await
                .map_err(|e| e.to_string())?;
            let _ = s.ui_tx.send(UiEvent::ThreadUpdated { gm_thrid });
            Ok(true)
        }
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
) -> Result<(), String> {
    let (ack, rx) = oneshot::channel();
    s.imap_tx
        .send(ImapCommand::MoveOut {
            gm_thrid,
            uids,
            dest,
            ack,
        })
        .await
        .map_err(|_| "imap worker gone".to_string())?;
    match tokio::time::timeout(IMAP_WAIT, rx).await {
        Ok(Ok(r)) => r,
        Ok(Err(_)) => Err("imap worker dropped the request".into()),
        Err(_) => Err("imap request timed out".into()),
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
                // The worker is offline: the rest would fail the same way.
                break;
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
