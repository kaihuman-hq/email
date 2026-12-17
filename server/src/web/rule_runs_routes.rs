//! Rule run log: `GET /rules/runs?days=1|3|7|14&rule=<id>&limit=&offset=` (HTML pane page, or
//! JSON with `Accept: application/json`). API: `docs/workflow-api.md`, "rule_runs API".

use axum::Router;
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::Response;
use axum::routing::get;
use maud::{Markup, html};
use serde::{Deserialize, Serialize};

use super::AppState;
use super::error::{AppError, AppResult};
use super::templates::{back_button, empty_state, time_el};
use super::workflow_routes::reply;
use crate::db::now_unix;
use crate::db::rule_runs::{self, Range, RuleCount, Run};
use crate::workflow::smart::Action;

const PAGE: i64 = 50;
const DAYS: [(i64, &str); 4] = [
    (1, "Last 24 h"),
    (3, "3 days"),
    (7, "7 days"),
    (14, "14 days"),
];

pub fn router() -> Router<AppState> {
    Router::new().route("/rules/runs", get(runs))
}

#[derive(Debug, Deserialize)]
pub struct RunsQuery {
    pub days: Option<String>,
    pub rule: Option<i64>,
    pub limit: Option<i64>,
    #[serde(default)]
    pub offset: i64,
}

#[derive(Debug, Serialize)]
pub struct Runs {
    pub days: i64,
    pub rule: Option<i64>,
    /// Hits in the window for the chosen rule (all rules without a filter).
    pub total: i64,
    pub offset: i64,
    pub limit: i64,
    pub by_rule: Vec<RuleCount>,
    pub runs: Vec<Run>,
}

async fn runs(
    State(s): State<AppState>,
    h: HeaderMap,
    Query(q): Query<RunsQuery>,
) -> AppResult<Response> {
    let days = match q.days.as_deref() {
        None | Some("") => 1,
        Some(d) => d
            .parse::<i64>()
            .ok()
            .filter(|d| (1..=14).contains(d))
            .ok_or_else(|| AppError::bad("`days` is 1 to 14"))?,
    };
    let limit = q.limit.unwrap_or(PAGE).clamp(1, 500);
    let (rule, offset) = (q.rule, q.offset.max(0));
    let data =
        s.db.call(move |c| {
            let now = now_unix();
            let range = Range {
                since: now - days * 86_400,
                until: now + 1,
            };
            let by_rule = rule_runs::counts_by_rule(c, range)?;
            let total = match rule {
                Some(r) => by_rule.iter().filter(|b| b.rule_id == r).map(|b| b.n).sum(),
                None => by_rule.iter().map(|b| b.n).sum(),
            };
            Ok(Runs {
                days,
                rule,
                total,
                offset,
                limit,
                runs: rule_runs::list(c, range, rule, limit, offset)?,
                by_rule,
            })
        })
        .await?;
    Ok(reply(&h, &data, |d| page(d, now_unix())))
}

fn url(days: i64, rule: Option<i64>, offset: i64) -> String {
    let mut u = format!("/rules/runs?days={days}");
    if let Some(r) = rule {
        u.push_str(&format!("&rule={r}"));
    }
    if offset > 0 {
        u.push_str(&format!("&offset={offset}"));
    }
    u
}

fn action_text(a: &Action) -> String {
    match a {
        Action::AddLabel { label } => format!("label {label}"),
        Action::RemoveLabel { label } => format!("remove label {label}"),
        Action::Archive => "archive".into(),
        Action::Move { container } => {
            format!("move to {}", crate::db::Container::as_str(*container))
        }
        Action::MarkRead => "mark read".into(),
        Action::SetNeedsAction { value: true } => "flag needs you".into(),
        Action::SetNeedsAction { value: false } => "clear flag".into(),
        Action::MoveToDev => "move to Dev".into(),
        Action::KeepNewest => "keep newest".into(),
        Action::Delete => "delete".into(),
        Action::DeleteAfter { days } => format!("delete after {days} days"),
    }
}

pub fn page(d: &Runs, now: i64) -> Markup {
    let link = |href: String, text: String, on: bool| {
        html! {
            a.chip href={"#rules-runs"} hx-get=(href) hx-target="#pane" aria-current=[on.then_some("true")] { (text) }
        }
    };
    html! {
        section #rule-runs.pane-page {
            header.pane-head {
                (back_button())
                div.pane-title {
                    h1 { "Rule log" }
                    p.muted { "Every time a rule ran on mail. Kept for 14 days." }
                }
                a.btn.btn-sm.btn-ghost href="#rules" hx-get="/smart-rules" hx-target="#pane" { "Rules" }
            }
            nav.rr-filter aria-label="Time window" {
                @for (n, t) in DAYS { (link(url(n, d.rule, 0), t.to_string(), n == d.days)) }
            }
            @if !d.by_rule.is_empty() {
                nav.rr-filter aria-label="Rule" {
                    (link(url(d.days, None, 0), "All rules".into(), d.rule.is_none()))
                    @for b in &d.by_rule {
                        (link(url(d.days, Some(b.rule_id), 0),
                              format!("{} · {}", if b.rule_name.is_empty() { "(deleted rule)" } else { &b.rule_name }, b.n),
                              d.rule == Some(b.rule_id)))
                    }
                }
            }
            @if d.runs.is_empty() {
                (empty_state("check", "No rule runs", "Nothing matched a rule in this window."))
            } @else {
                ul.rr-list {
                    @for r in &d.runs {
                        li.rr-row data-thread=(r.gm_thrid) {
                            a.rr-subject href={"#thread-" (r.gm_thrid)} hx-get={"/threads/" (r.gm_thrid)} hx-target="#pane" {
                                (if r.subject.is_empty() { "(no subject)" } else { r.subject.as_str() })
                            }
                            span.muted.rr-from { (r.from_addr) }
                            span.rr-rule {
                                b { (if r.rule_name.is_empty() { "(deleted rule)" } else { &r.rule_name }) }
                                @if r.source == "apply" { " " span.chip.chip-info { "applied to existing" } }
                            }
                            span.muted.rr-acts { (r.actions.iter().map(action_text).collect::<Vec<_>>().join(", ")) }
                            (time_el(r.at, now))
                        }
                    }
                }
                @if d.offset + (d.runs.len() as i64) < d.total {
                    button.btn.btn-sm type="button" hx-get=(url(d.days, d.rule, d.offset + d.limit)) hx-target="#pane" { "Older" }
                }
                @if d.offset > 0 {
                    button.btn.btn-sm.btn-ghost type="button" hx-get=(url(d.days, d.rule, (d.offset - d.limit).max(0))) hx-target="#pane" { "Newer" }
                }
            }
        }
    }
}
