//! JSON shapes of the WP-S4 manage API (`docs/plans/mobile2-plan.md`, section 3).
//! v1 conventions: snake_case, ids = decimal strings, unix seconds, absent = omitted.
//! Each owner adds its structs only between its own section markers.

use serde::{Deserialize, Serialize};

// --- section: rules, senders ---
use crate::workflow::smart::{Action, Condition, Conditions};

/// A smart rule as stored (`id` is a decimal string).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub position: i64,
    pub conditions: Conditions,
    pub actions: Vec<Action>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rules {
    pub smart: Vec<Rule>,
    pub sender_total: usize,
}

/// Body of `POST /rules` and `PUT /rules/{id}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleBody {
    pub name: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    pub conditions: Conditions,
    #[serde(default)]
    pub actions: Vec<Action>,
}

fn yes() -> bool {
    true
}

/// Body of `POST /rules/{id}/state`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<i64>,
}

/// Body of `POST /rules/preview`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RulePreviewBody {
    pub conditions: Conditions,
}

/// Answer of preview / apply: match count and up to 50 thread ids.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleMatches {
    pub n: usize,
    pub threads: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleFacts {
    pub from_addr: String,
    pub from_name: String,
    pub subject: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_own: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleCandidate {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    pub checked: bool,
    pub condition: Condition,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleFromThread {
    pub facts: RuleFacts,
    pub candidates: Vec<RuleCandidate>,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SenderRuleItem {
    pub addr: String,
    pub decision: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    pub n: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SenderRules {
    pub items: Vec<SenderRuleItem>,
    /// `null` on the last page (plan section 3: `next: string | null`).
    #[serde(default)]
    pub next: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CategoryBody {
    pub addr: String,
    pub category: Option<String>,
    #[serde(default)]
    pub domain: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CategoryState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    pub source: String,
}

#[cfg(test)]
mod rules_tests {
    use super::*;

    #[test]
    fn shapes_round_trip() {
        let r: Rule = serde_json::from_str(
            r#"{"id":"3","name":"n","enabled":true,"position":1,
            "conditions":{"match":"all","conditions":[{"field":"from","op":"equals","value":"a@b.c","negate":true}]},
            "actions":[{"type":"add_label","label":"X"},{"type":"archive"}]}"#,
        )
        .unwrap();
        let v = serde_json::to_value(&r).unwrap();
        assert_eq!(serde_json::from_value::<Rule>(v).unwrap(), r);
        let c = CategoryBody {
            addr: "a@b.c".into(),
            category: None,
            domain: true,
        };
        let v = serde_json::to_value(&c).unwrap();
        assert_eq!(serde_json::from_value::<CategoryBody>(v).unwrap(), c);
        let s = SenderRules {
            items: vec![SenderRuleItem {
                addr: "@x.com".into(),
                decision: "allow".into(),
                target: Some("feed".into()),
                n: 2,
            }],
            next: None,
        };
        let v = serde_json::to_value(&s).unwrap();
        assert!(v["next"].is_null(), "last page: next = null");
        assert_eq!(serde_json::from_value::<SenderRules>(v).unwrap(), s);
        let st = RuleState {
            enabled: None,
            position: Some(2),
        };
        assert_eq!(serde_json::to_string(&st).unwrap(), r#"{"position":2}"#);
    }
}
// --- end: rules, senders ---

// --- section: outbox, unsubscribe, sync, prefs, signatures ---

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduledItem {
    pub id: String,
    pub to: Vec<String>,
    pub subject: String,
    pub send_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailedItem {
    pub id: String,
    pub to: Vec<String>,
    pub subject: String,
    pub error: String,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnfiledItem {
    pub id: String,
    pub subject: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutboxOut {
    pub scheduled: Vec<ScheduledItem>,
    pub failed: Vec<FailedItem>,
    pub unfiled: Vec<UnfiledItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefileOut {
    pub filed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Upload {
    pub id: String,
    pub name: String,
    pub size: u64,
    #[serde(rename = "type")]
    pub kind: String,
}

/// `GET /outbox/{id}/resend`: the failed mail as send fields plus its stored files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResendOut {
    pub from: String,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub subject: String,
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
    pub mode: String,
    pub quote: String,
    pub uploads: Vec<Upload>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnsubscribeOut {
    /// `post` / `mailto` / `link`.
    pub method: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub moved_to: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sig {
    pub addr: String,
    pub markdown: String,
    pub new_mail: bool,
    pub replies: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SigIn {
    pub markdown: String,
    pub new_mail: bool,
    pub replies: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SigsOut {
    pub items: Vec<Sig>,
}
/// `GET /sync/problems`: one parked Gmail change (refused 5 times).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncProblem {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    /// `labels` or `flags`.
    pub kind: String,
    pub add: Vec<String>,
    pub remove: Vec<String>,
    pub tries: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Unix seconds the change was first queued.
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncProblems {
    pub items: Vec<SyncProblem>,
}
// --- end: outbox, unsubscribe, sync, prefs, signatures ---

// --- section: activity, projects ---
/// Heat map: `first_day` = ISO date (local) of the first cell (a Monday); `days` and `levels`
/// run from there, padded with zeros to 53 whole weeks (371 entries).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Heat {
    pub first_day: String,
    pub days: Vec<i64>,
    pub levels: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Busiest {
    pub hour: i64,
    pub n: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Top {
    pub addr: String,
    pub name: String,
    pub n: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Others {
    pub n: i64,
    pub senders: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub received: i64,
    pub sent: i64,
    pub rules: i64,
    pub archived: i64,
    pub deleted: i64,
    pub spam: i64,
    pub senders: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub busiest: Option<Busiest>,
    pub top: Vec<Top>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub others: Option<Others>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compare: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reports {
    pub yesterday: Report,
    pub week: Report,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleRun {
    pub at: i64,
    pub thread: String,
    pub from: String,
    pub subject: String,
    pub actions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleActivity {
    pub rule_id: String,
    pub name: String,
    pub total: i64,
    pub last_at: i64,
    pub actions: Vec<String>,
    pub runs: Vec<RuleRun>,
}

/// `GET /activity`; `arrivals` = `[bucket start, mail]` of the requested range, oldest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityOut {
    pub heat: Heat,
    pub report: Reports,
    pub arrivals: Vec<(i64, i64)>,
    pub rules: Vec<RuleActivity>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub name: String,
    pub threads: i64,
    pub unread_threads: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_at: Option<i64>,
    pub contacts: i64,
    pub hue: i64,
    pub editable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectsOut {
    pub items: Vec<Project>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectOut {
    pub project: Project,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectCreateIn {
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectRenameIn {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectContactOut {
    pub addr: String,
    pub name: String,
    pub sent: i64,
    pub recv: i64,
    pub last_at: i64,
    pub mine: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactsOut {
    pub items: Vec<ProjectContactOut>,
}
// --- end: activity, projects ---
