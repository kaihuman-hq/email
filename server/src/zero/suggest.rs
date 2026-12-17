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

mod live;
mod rule;
mod run;
#[cfg(test)]
mod tests;

pub use live::{TOASTS_PER_DAY, after_action, after_actions, list};
pub use rule::{rule_condition, rule_input};
pub use run::{accept, after, after_many, dismiss};

/// `delete_after` presets (days); the suggestion takes the first >= the median age at delete.
pub const DELETE_AFTER_PRESETS: [i64; 4] = [1, 7, 14, 30];

fn action(id: &str, days: Option<i64>, to: Option<&str>) -> SuggestAction {
    SuggestAction {
        id: id.into(),
        days,
        to: to.map(str::to_string),
    }
}

fn days_word(d: i64) -> String {
    if d == 1 {
        "1 day".into()
    } else {
        format!("{d} days")
    }
}

/// Scores one key. `None` = below every bar or guarded (answered sender, existing rule).
/// Human senders only get "move"; sensitive senders (finance, health, gov, personal) need
/// double counts. Silenced keys are filtered by the caller.
pub fn score(s: &Stats, now: i64) -> Option<Suggestion> {
    if s.has_rule || s.answered || s.key.is_empty() {
        return None;
    }
    let k = if s.sensitive { 2 } else { 1 };
    let days = if s.first_at > 0 {
        ((now - s.first_at).max(0) / 86_400 + 1).min(crate::db::triage_log::WINDOW_DAYS)
    } else {
        0
    };
    let name = if s.name.trim().is_empty() {
        s.key.split_once(':').map_or(s.key.as_str(), |(_, v)| v)
    } else {
        s.name.trim()
    };
    let out = |text: String, n: i64, unopened: i64, actions: Vec<SuggestAction>| {
        Some(Suggestion {
            key: s.key.clone(),
            text,
            evidence: Evidence { n, unopened, days },
            actions,
        })
    };
    if !s.human && s.deleted >= 3 * k {
        if s.deleted_unopened * 5 >= s.deleted * 4 {
            return out(
                format!(
                    "You deleted {} from {name}, {} unopened. Always delete?",
                    s.deleted, s.deleted_unopened
                ),
                s.deleted,
                s.deleted_unopened,
                vec![
                    action("delete", None, None),
                    action("delete_after", Some(7), None),
                ],
            );
        }
        let d = DELETE_AFTER_PRESETS
            .into_iter()
            .find(|p| p * 86_400 >= s.delete_age_median)
            .unwrap_or(30);
        return out(
            format!("Delete {name} mail after {}?", days_word(d)),
            s.deleted,
            s.deleted_unopened,
            vec![action("delete_after", Some(d), None)],
        );
    }
    if !s.human && s.done_unopened >= 5 * k && s.done_unopened * 5 >= s.done * 4 {
        return out(
            format!("Skip the inbox for {name} (straight to Done)?"),
            s.done,
            s.done_unopened,
            vec![action("archive", None, None)],
        );
    }
    if s.done_from_needs >= 5 * k {
        return out(
            format!("Send {name} to Records?"),
            s.done_from_needs,
            0,
            vec![action("move", None, Some("paper-trail"))],
        );
    }
    None
}
