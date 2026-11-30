//! Task 1: backfill + IDLE loop + ImapCommand consumer.
//! Stub — implemented by the IMAP session. Drains commands so senders never block.

use tokio::sync::mpsc;

use super::ImapCommand;
use crate::web::AppState;

pub async fn run_sync(state: AppState, mut rx: mpsc::Receiver<ImapCommand>) {
    let _ = &state;
    tracing::warn!("IMAP sync not implemented yet; dropping commands");
    while let Some(cmd) = rx.recv().await {
        match cmd {
            ImapCommand::AppendSent { outbox_id, ack, .. } => {
                tracing::warn!(%outbox_id, "AppendSent dropped (IMAP not implemented)");
                if let Some(ack) = ack {
                    let _ = ack.send(Err("imap not implemented".into()));
                }
            }
            ImapCommand::SetContainer { gm_thrid, .. } => {
                tracing::warn!(gm_thrid, "SetContainer dropped (IMAP not implemented)");
            }
        }
    }
}
