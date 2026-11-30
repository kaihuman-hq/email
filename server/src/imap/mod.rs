//! Gmail IMAP: TLS client, sync/IDLE worker, MIME parsing.

pub mod client;
pub mod parse;
pub mod sync;

use tokio::sync::oneshot;

pub use sync::run_sync;

/// Mailbox synced for all mail.
pub const ALL_MAIL: &str = "[Gmail]/All Mail";
/// Mailbox receiving APPENDed sent copies.
pub const SENT_MAIL: &str = "[Gmail]/Sent Mail";

/// Outbound IMAP mutations, consumed by the sync worker (breaks IDLE to run them).
#[derive(Debug)]
pub enum ImapCommand {
    /// `UID STORE <uids> +X-GM-LABELS (add)` / `-X-GM-LABELS (remove)` on All Mail.
    SetContainer {
        gm_thrid: i64,
        uids: Vec<u32>,
        add: Vec<String>,
        remove: Vec<String>,
    },
    /// `APPEND "[Gmail]/Sent Mail" (\Seen)` of `raw`. `ack` (if set) receives the outcome.
    AppendSent {
        raw: Vec<u8>,
        outbox_id: String,
        ack: Option<oneshot::Sender<Result<(), String>>>,
    },
    /// Deep archive search: `UID SEARCH X-GM-RAW "<query>"` on All Mail; messages not yet
    /// stored are fetched and ingested (no triage). `ack` receives the matching X-GM-THRIDs,
    /// newest first.
    SearchRaw {
        query: String,
        ack: oneshot::Sender<Result<Vec<i64>, String>>,
    },
}
