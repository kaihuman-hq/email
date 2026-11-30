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
    /// `UID STORE <uids> +FLAGS (add)` / `-FLAGS (remove)` on All Mail (e.g. `\Seen`).
    SetFlags {
        uids: Vec<u32>,
        add: Vec<String>,
        remove: Vec<String>,
    },
    /// `APPEND "[Gmail]/Sent Mail" (\Seen)` of `raw`, skipped when a sent copy with
    /// `message_id` already exists (idempotent). `ack` (if set) receives the outcome;
    /// a command whose ack receiver is gone (caller timed out) is dropped unrun.
    AppendSent {
        raw: Vec<u8>,
        outbox_id: String,
        message_id: String,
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
