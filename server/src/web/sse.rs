//! Live UI events pushed over `GET /events` (SSE handler added by the web session).

use serde::{Deserialize, Serialize};

use crate::db::outbox::OutboxStatus;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UiEvent {
    NewMail {
        gm_thrid: i64,
    },
    ThreadUpdated {
        gm_thrid: i64,
    },
    OutboxStatus {
        id: String,
        status: OutboxStatus,
    },
    /// A calendar write: open calendar tabs refetch.
    CalChanged,
    /// A server draft changed without the browser's doing: `kind` is `imported` (written in
    /// Gmail) or `dropped` (its Gmail copy was sent or deleted there).
    DraftChanged {
        key: String,
        kind: String,
    },
}

impl UiEvent {
    /// SSE `event:` name.
    pub fn name(&self) -> &'static str {
        match self {
            UiEvent::NewMail { .. } => "new_mail",
            UiEvent::ThreadUpdated { .. } => "thread_updated",
            UiEvent::OutboxStatus { .. } => "outbox_status",
            UiEvent::CalChanged => "cal-changed",
            UiEvent::DraftChanged { .. } => "draft-changed",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_shape() {
        let e = UiEvent::OutboxStatus {
            id: "x".into(),
            status: OutboxStatus::SentUnarchived,
        };
        assert_eq!(
            serde_json::to_string(&e).unwrap(),
            r#"{"type":"outbox_status","id":"x","status":"sent_unarchived"}"#
        );
        assert_eq!(e.name(), "outbox_status");
        assert_eq!(
            serde_json::to_string(&UiEvent::CalChanged).unwrap(),
            r#"{"type":"cal_changed"}"#
        );
        assert_eq!(UiEvent::CalChanged.name(), "cal-changed");
    }
}
