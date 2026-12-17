//! Rule suggestions learned from `triage_log` (zero plan F2). Pure `score` over per-key stats;
//! storage in `db::triage_log`. JSON shape: plan section 5 (`GET /api/v1/suggestions`).

use serde::{Deserialize, Serialize};

/// Per-key counts over the last 60 days (`db::triage_log::stats`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Stats {
    /// `from:<addr>`, `stack:<key>`, `list:<id>`, `domain:<d>`.
    pub key: String,
    /// Display name for the text ("Stripe").
    pub name: String,
    pub deleted: i64,
    pub deleted_unopened: i64,
    /// Median age (seconds) at delete of opened deletes.
    pub delete_age_median: i64,
    pub done: i64,
    pub done_unopened: i64,
    /// Done after reading from Needs answer.
    pub done_from_needs: i64,
    pub move_feed: i64,
    /// First and last row (unix), for "last N days".
    pub first_at: i64,
    pub last_at: i64,
    /// Guards.
    pub human: bool,
    pub answered: bool,
    pub sensitive: bool,
    pub has_rule: bool,
}

/// One suggestion: what to say and the actions offered (first = default).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Suggestion {
    pub key: String,
    pub text: String,
    pub evidence: Evidence,
    pub actions: Vec<SuggestAction>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Evidence {
    pub n: i64,
    pub unopened: i64,
    pub days: i64,
}

/// `delete | delete_after | archive | move`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SuggestAction {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
}

/// `GET /api/v1/suggestions`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Suggestions {
    pub items: Vec<Suggestion>,
}

/// `POST /api/v1/suggestions/accept` body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AcceptIn {
    pub key: String,
    pub action: String,
    #[serde(default)]
    pub days: Option<i64>,
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub apply: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AcceptOut {
    pub rule_id: i64,
    pub applied: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DismissIn {
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DismissOut {
    pub until: i64,
}

/// Scores one key. `None` = below every bar or guarded.
pub fn score(_s: &Stats, _now: i64) -> Option<Suggestion> {
    None
}
