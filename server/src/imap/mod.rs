//! Gmail IMAP: TLS client, sync/IDLE worker, MIME parsing.

pub mod client;
pub mod draft_import;
pub mod draft_mime;
pub mod labels;
pub mod parse;
pub mod sync;

use tokio::sync::oneshot;

pub use sync::run_sync;

/// Fallback name of the all-mail mailbox (English UI).
pub const ALL_MAIL: &str = "[Gmail]/All Mail";
/// Fallback name of the sent mailbox (English UI).
pub const SENT_MAIL: &str = "[Gmail]/Sent Mail";
/// Fallback name of the spam mailbox (English UI).
pub const SPAM: &str = "[Gmail]/Spam";
/// Fallback name of the trash mailbox (English UI).
pub const TRASH: &str = "[Gmail]/Trash";
/// Fallback name of the drafts mailbox (English UI).
pub const DRAFTS: &str = "[Gmail]/Drafts";

/// Resolved (possibly localized) special-use mailbox names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mailboxes {
    /// Mailbox synced for all mail (`\All`).
    pub all: String,
    /// Mailbox receiving APPENDed sent copies (`\Sent`).
    pub sent: String,
    /// Spam mailbox (`\Junk`).
    pub junk: String,
    /// Trash mailbox (`\Trash`): target of "delete" for spam.
    pub trash: String,
    /// Drafts mailbox (`\Drafts`): target of the draft mirror's APPEND.
    pub drafts: String,
}

impl Default for Mailboxes {
    fn default() -> Self {
        Self {
            all: ALL_MAIL.into(),
            sent: SENT_MAIL.into(),
            junk: SPAM.into(),
            trash: TRASH.into(),
            drafts: DRAFTS.into(),
        }
    }
}

/// Pick the `\All` and `\Sent` mailboxes from LIST results (name, attributes);
/// each falls back to the English constant when absent.
pub fn resolve_mailboxes(list: &[(String, Vec<String>)]) -> Mailboxes {
    let find = |attr: &str| {
        list.iter()
            .find(|(_, attrs)| attrs.iter().any(|a| a.eq_ignore_ascii_case(attr)))
            .map(|(n, _)| n.clone())
    };
    let d = Mailboxes::default();
    Mailboxes {
        all: find("\\All").unwrap_or(d.all),
        sent: find("\\Sent").unwrap_or(d.sent),
        junk: find("\\Junk").unwrap_or(d.junk),
        trash: find("\\Trash").unwrap_or(d.trash),
        drafts: find("\\Drafts").unwrap_or(d.drafts),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(n: &str, a: &[&str]) -> (String, Vec<String>) {
        (n.into(), a.iter().map(|s| s.to_string()).collect())
    }

    #[test]
    fn resolves_german_names() {
        let l = vec![
            e("INBOX", &["\\HasNoChildren"]),
            e("[Gmail]/Alle Nachrichten", &["\\HasNoChildren", "\\All"]),
            e("[Gmail]/Gesendet", &["\\HasNoChildren", "\\Sent"]),
            e("[Gmail]/Spam", &["\\HasNoChildren", "\\Junk"]),
            e("[Gmail]/Papierkorb", &["\\Trash"]),
        ];
        let m = resolve_mailboxes(&l);
        assert_eq!(m.junk, "[Gmail]/Spam");
        assert_eq!(m.trash, "[Gmail]/Papierkorb");
        assert_eq!(m.all, "[Gmail]/Alle Nachrichten");
        assert_eq!(m.sent, "[Gmail]/Gesendet");
        assert_eq!(m.drafts, DRAFTS);
        let l = vec![e("[Gmail]/Entw\u{fc}rfe", &["\\Drafts"])];
        assert_eq!(resolve_mailboxes(&l).drafts, "[Gmail]/Entw\u{fc}rfe");
    }

    #[test]
    fn falls_back_to_defaults() {
        assert_eq!(resolve_mailboxes(&[]), Mailboxes::default());
        let m = resolve_mailboxes(&[e("INBOX", &[]), e("X", &["\\Sent"])]);
        assert_eq!(m.all, ALL_MAIL);
        assert_eq!(m.sent, "X");
    }
}

/// Error an acked command gets while the worker is disconnected.
pub const IMAP_OFFLINE: &str = "imap offline";

/// Outbound IMAP mutations, consumed by the sync worker (breaks IDLE to run them).
#[derive(Debug)]
pub enum ImapCommand {
    /// `UID STORE <uids> +X-GM-LABELS (add)` / `-X-GM-LABELS (remove)` on All Mail
    /// (containers `c/*`, `\Inbox` and user labels). Added user labels unknown to
    /// `gmail_labels` are created first (`CREATE`). Empty `uids` with a `gm_thrid`
    /// means "every stored message of that thread".
    SetLabels {
        gm_thrid: Option<i64>,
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
    /// `APPEND` of the mirrored draft `key` (at `rev`) to Gmail Drafts, skipped when a copy
    /// with `message_id` exists. OK updates `gmail_drafts`, NO / BAD backs the draft off.
    /// Always backed by a `draft:{key}` write-ahead row; no ack (nobody waits).
    AppendDraft {
        raw: Vec<u8>,
        key: String,
        rev: i64,
        message_id: String,
    },
    /// Deep archive search: `UID SEARCH X-GM-RAW "<query>"` on All Mail; messages not yet
    /// stored are fetched and ingested (no triage). `ack` receives the matching X-GM-THRIDs,
    /// newest first.
    SearchRaw {
        query: String,
        ack: oneshot::Sender<Result<Vec<i64>, String>>,
    },
    /// `LIST "" "*"` → replace the stored user labels (`gmail_labels`); `ack` gets them.
    ListLabels {
        ack: oneshot::Sender<Result<Vec<String>, String>>,
    },
    /// Fetch the newest `limit` messages of the `\Junk` mailbox into `spam_messages`
    /// (replacing the previous snapshot); `ack` gets the stored count.
    FetchSpam {
        limit: usize,
        ack: oneshot::Sender<Result<usize, String>>,
    },
    /// Act on one stored spam message: move it to INBOX (not spam) or to Trash.
    Spam {
        gm_msgid: i64,
        action: SpamAction,
        ack: oneshot::Sender<Result<(), String>>,
    },
    /// `UID MOVE` a stored thread's messages out of All Mail into `dest` (delete → Trash,
    /// report spam → Junk). UIDs no longer in All Mail, or now holding a message of another
    /// thread (`X-GM-THRID` checked), are skipped; none left is success.
    /// Not replayed offline: the ack gets [`IMAP_OFFLINE`]; the caller keeps its state and retries.
    MoveOut {
        gm_thrid: i64,
        uids: Vec<u32>,
        dest: MoveDest,
        ack: oneshot::Sender<Result<(), String>>,
    },
    /// Fetch the whole raw message `gm_msgid` (`BODY.PEEK[]` on All Mail, size-capped like
    /// ingest). Errors: [`IMAP_OFFLINE`], [`FETCH_NOT_FOUND`], [`FETCH_TOO_LARGE`] (the message
    /// is over the size cap). Not replayed offline.
    FetchRaw {
        gm_msgid: i64,
        ack: oneshot::Sender<Result<Vec<u8>, String>>,
    },
    /// Nothing to run: wakes the worker so it reads `imap_queue` (rows inserted by
    /// `web::routes::queue_imap`). Dropped when the channel is full (the row stays).
    Wake,
}

impl ImapCommand {
    /// The durable form of a label / flag mutation (stored in `imap_queue`); `None` for
    /// request / reply commands, which stay on the channel.
    pub fn durable(&self) -> Option<crate::db::workflow::GmailOp> {
        use crate::db::workflow::GmailOp;
        match self {
            ImapCommand::SetLabels {
                gm_thrid,
                uids,
                add,
                remove,
            } => Some(GmailOp::Labels {
                gm_thrid: *gm_thrid,
                uids: uids.clone(),
                add: add.clone(),
                remove: remove.clone(),
            }),
            ImapCommand::SetFlags { uids, add, remove } => Some(GmailOp::Flags {
                uids: uids.clone(),
                add: add.clone(),
                remove: remove.clone(),
            }),
            _ => None,
        }
    }
}

/// `FetchRaw` error: the message is not stored or no longer in All Mail.
pub const FETCH_NOT_FOUND: &str = "not found";
/// `FetchRaw` error: the message is over the size cap (25 MB).
pub const FETCH_TOO_LARGE: &str = "too large";

/// Special-use mailbox a [`ImapCommand::MoveOut`] moves into.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MoveDest {
    /// `\Trash` (Gmail purges it after 30 days).
    Trash,
    /// `\Junk` (Gmail's spam folder).
    Junk,
}

impl MoveDest {
    /// Resolved mailbox name for this destination.
    pub fn mailbox(self, boxes: &Mailboxes) -> &str {
        match self {
            MoveDest::Trash => &boxes.trash,
            MoveDest::Junk => &boxes.junk,
        }
    }
}

/// What to do with a spam message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SpamAction {
    /// `UID MOVE` to `INBOX` (Gmail marks it not-spam; normal sync ingests it).
    NotSpam,
    /// `UID MOVE` to Trash (recoverable for 30 days in Gmail).
    Delete,
}

impl From<crate::db::workflow::GmailOp> for ImapCommand {
    fn from(op: crate::db::workflow::GmailOp) -> Self {
        use crate::db::workflow::GmailOp;
        match op {
            GmailOp::Labels {
                gm_thrid,
                uids,
                add,
                remove,
            } => ImapCommand::SetLabels {
                gm_thrid,
                uids,
                add,
                remove,
            },
            GmailOp::Flags { uids, add, remove } => ImapCommand::SetFlags { uids, add, remove },
        }
    }
}
