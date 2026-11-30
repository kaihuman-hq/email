//! LLM triage / drafting / extraction. Phase 3 — stubs return `None`.

use crate::config::AiConfig;
use crate::db::Container;
use crate::imap::parse::ParsedMessage;

/// Suggested container for a message the rules could not place.
pub async fn suggest_container(_cfg: &AiConfig, _msg: &ParsedMessage) -> Option<Container> {
    None
}

/// Structured extraction attached to kaihuman promotions.
pub async fn extract(_cfg: &AiConfig, _thread_text: &str) -> Option<serde_json::Value> {
    None
}
