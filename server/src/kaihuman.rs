//! kaihuman webhook client (spec §7.5). `promote` is implemented in Phase 1
//! by the web/kaihuman session; bootstrap ships the payload type + signature.

use serde::{Deserialize, Serialize};

use crate::web::AppState;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromotePayload {
    pub source: String,
    /// Decimal string (u64 does not round-trip through JS numbers).
    pub gm_thrid: String,
    pub deep_link: String,
    pub subject: String,
    pub from: String,
    pub snippet: String,
    pub extracted: Option<serde_json::Value>,
}

#[derive(Debug, thiserror::Error)]
pub enum KaihumanError {
    #[error("kaihuman integration disabled")]
    Disabled,
    #[error("thread {0} not found")]
    NotFound(i64),
    #[error("kaihuman request failed: {0}")]
    Http(String),
    #[error(transparent)]
    Db(#[from] crate::db::DbError),
}

/// Push thread `gm_thrid` to kaihuman; returns the stored `kaihuman_ref`.
pub async fn promote(state: &AppState, gm_thrid: i64) -> Result<String, KaihumanError> {
    if !state.cfg.kaihuman.enabled {
        return Err(KaihumanError::Disabled);
    }
    Err(KaihumanError::Http(format!(
        "promote({gm_thrid}) not implemented yet"
    )))
}
