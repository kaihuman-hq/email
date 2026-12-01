//! Gmail IMAP: TLS client, sync/IDLE worker, MIME parsing.

pub mod client;
pub mod labels;
pub mod parse;
pub mod sync;

use tokio::sync::oneshot;

pub use sync::run_sync;

/// Fallback name of the all-mail mailbox (English UI).
pub const ALL_MAIL: &str = "[Gmail]/All Mail";
/// Fallback name of the sent mailbox (English UI).
pub const SENT_MAIL: &str = "[Gmail]/Sent Mail";

/// Resolved (possibly localized) special-use mailbox names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mailboxes {
    /// Mailbox synced for all mail (`\All`).
    pub all: String,
    /// Mailbox receiving APPENDed sent copies (`\Sent`).
    pub sent: String,
}

impl Default for Mailboxes {
    fn default() -> Self {
        Self {
            all: ALL_MAIL.into(),
            sent: SENT_MAIL.into(),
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
        ];
        let m = resolve_mailboxes(&l);
        assert_eq!(m.all, "[Gmail]/Alle Nachrichten");
        assert_eq!(m.sent, "[Gmail]/Gesendet");
    }

    #[test]
    fn falls_back_to_defaults() {
        assert_eq!(resolve_mailboxes(&[]), Mailboxes::default());
        let m = resolve_mailboxes(&[e("INBOX", &[]), e("X", &["\\Sent"])]);
        assert_eq!(m.all, ALL_MAIL);
        assert_eq!(m.sent, "X");
    }
}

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
