//! Sweep (zero plan F1): open mail as batches, best batch first, one suggested action each.
//! JSON shape: plan section 5 (`GET /api/v1/sweep`, op `sweep`, `POST /api/v1/sweep/setup`).

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::db::DbResult;

/// Seconds of owner time estimated per batch (header "about 2 min").
pub const SECONDS_PER_BATCH: i64 = 15;

/// The whole Sweep view.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Sweep {
    pub batches: Vec<Batch>,
    pub setup: Setup,
    /// Threads over all batches.
    pub total: i64,
    pub est_seconds: i64,
}

/// One-time setup cards still to offer (true = show the card).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Setup {
    pub notice_rules: bool,
    pub feed_expire: bool,
}

/// Where a batch comes from, in the order batches take threads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Expired,
    Superseded,
    Proposed,
    Notice,
    Feed,
    Todo,
    Rest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Batch {
    /// `expired:<kind>`, `superseded:<key>`, `proposed`, `notice:<key>`, `feed:<key>`,
    /// `todo:stale`, `rest`.
    pub id: String,
    pub source: Source,
    pub title: String,
    pub count: i64,
    pub unread: i64,
    pub why: String,
    /// Thread ids (`gm_thrid` as decimal strings, like every `/api/v1` id), newest first.
    pub ids: Vec<String>,
    /// Up to 3.
    pub sample: Vec<Sample>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar: Option<Avatar>,
    pub suggest: Act,
    pub alts: Vec<Act>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule: Option<RuleHint>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub id: String,
    pub subject: String,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Avatar {
    pub addr: String,
    pub name: String,
}

/// `done | delete | delete_after | move | unsub_delete | snooze | keep`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Done,
    Delete,
    DeleteAfter,
    Move,
    UnsubDelete,
    Snooze,
    Keep,
}

/// A suggested or alternative action of a batch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Act {
    pub action: Action,
    /// `move`: target container (`feed`, `paper-trail`, `needs-answer`, ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// `delete_after`: days.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days: Option<i64>,
    /// `snooze`: unix seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<i64>,
}

impl Act {
    pub fn new(action: Action) -> Act {
        Act {
            action,
            to: None,
            days: None,
            until: None,
        }
    }
}

/// The rule a batch can save on act ("+ rule").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RuleHint {
    pub key: String,
    pub text: String,
    pub action: RuleAct,
}

/// Rule action as JSON `{"type":"move","container":"feed"}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RuleAct {
    Move { container: String },
    Delete,
    DeleteAfter { days: i64 },
    Archive,
}

/// Op `sweep` of `POST /api/v1/actions` and the form of desktop `POST /sweep/act`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SweepAct {
    pub batch: String,
    pub ids: Vec<String>,
    pub action: Action,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<i64>,
    #[serde(default)]
    pub rule: bool,
}

/// Result of a sweep act: the threads acted on and the rule saved.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SweepDone {
    pub done: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule_id: Option<i64>,
    /// `unsub_delete` whose unsubscribe failed: nothing was deleted (`done` is empty).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unsub_failed: bool,
}

/// `POST /api/v1/sweep/setup` body.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SetupIn {
    /// Notice kinds to write rules for (`code`, `shipping`, `order`, `ci`, `security`, `receipt`).
    #[serde(default)]
    pub notice_rules: Vec<String>,
    #[serde(default)]
    pub feed_expire_days: Option<i64>,
    #[serde(default)]
    pub records_expire_days: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SetupOut {
    pub rules: Vec<i64>,
}

/// Builds the Sweep view. `me` = my own addresses.
pub fn batches(conn: &Connection, now: i64, me: &[String]) -> DbResult<Sweep> {
    build::sweep(conn, now, me)
}

mod build;
mod pure;
mod run;
pub use run::{act, setup, undo};
