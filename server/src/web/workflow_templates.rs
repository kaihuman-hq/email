//! Minimal semantic markup for the workflow fragments (`workflow_routes`). Classes
//! are prefixed `wf-` and carry `data-*` hooks; styling is left to the design pass.

use maud::{Markup, html};

use super::help;
use super::templates::{avatar, back_button, empty_state, fmt_time, label, time_el, url_escape};
use super::workflow_routes::ApplyResult;
use crate::db::Container;
use crate::db::smart_rules::SmartRule;
use crate::db::workflow::{GroupSummary, LabelSummary, SpamRow, ThreadInfo};
use crate::workflow::smart::{Action, Condition, Field, MatchMode, Op};

fn subject(s: &str) -> &str {
    if s.trim().is_empty() {
        "(no subject)"
    } else {
        s
    }
}

/// One thread with its stack, labels and needs-action flag.
pub fn thread_row(t: &ThreadInfo) -> Markup {
    let th = &t.thread;
    html! {
        li.wf-thread data-gm-thrid=(th.gm_thrid) data-container=(th.container)
            data-unread=(th.unread_count) data-needs-action=(t.needs_action) {
            a href={"/threads/" (th.gm_thrid)} hx-get={"/threads/" (th.gm_thrid)} hx-target="#pane" {
                span.wf-subject { (subject(&th.subject)) }
                span.wf-snippet { (th.snippet) }
            }
            time datetime=(th.last_message_at) { (fmt_time(th.last_message_at)) }
            @if let Some(g) = &t.group {
                span.wf-group data-kind=(g.kind) data-key=(g.key) { (g.title) }
            }
            @if t.needs_action { mark.wf-needs-action { "Needs action" } }
            @if !t.labels.is_empty() {
                ul.wf-labels { @for l in &t.labels { li { (l) } } }
            }
            form.wf-needs-action-toggle hx-post={"/threads/" (th.gm_thrid) "/needs-action"} hx-swap="outerHTML"
                hx-target="closest li" {
                input type="hidden" name="value" value=(if t.needs_action { "false" } else { "true" });
                button type="submit" { (if t.needs_action { "Clear needs action" } else { "Mark needs action" }) }
            }
        }
    }
}

fn thread_list(title: &str, rows: &[ThreadInfo], empty: &str) -> Markup {
    html! {
        section.wf-list {
            h2 { (title) " " span.wf-count { (rows.len()) } }
            @if rows.is_empty() { p.wf-empty { (empty) } }
            @else { ol.wf-threads { @for t in rows { (thread_row(t)) } } }
        }
    }
}

fn group_actions(key: &str) -> Markup {
    html! {
        div.wf-group-actions {
            @for (action, text) in [("archive", "Archive all"), ("read", "Mark all read")] {
                form hx-post="/groups/action" hx-swap="none" {
                    input type="hidden" name="key" value=(key);
                    input type="hidden" name="action" value=(action);
                    button type="submit" { (text) }
                }
            }
            form hx-post="/groups/action" hx-swap="none" {
                input type="hidden" name="key" value=(key);
                input type="hidden" name="action" value="label";
                input type="text" name="label" placeholder="Label" required;
                button type="submit" { "Label all" }
            }
        }
    }
}

/// `GET /groups`.
pub fn groups(list: &[GroupSummary], container: Option<Container>) -> Markup {
    let q = container
        .map(|c| format!("&container={}", c.as_str()))
        .unwrap_or_default();
    html! {
        section.wf-groups {
            h2 { "Stacks" }
            @if list.is_empty() { p.wf-empty { "No stacks." } }
            ul {
                @for g in list {
                    li.wf-stack data-kind=(g.kind) data-key=(g.key) {
                        a href={"/groups/threads?key=" (url_escape(&g.key)) (q)}
                            hx-get={"/groups/threads?key=" (url_escape(&g.key)) (q)} hx-target="#list" {
                            span.wf-title { (g.title) }
                            span.wf-count title="Threads" { (g.threads) }
                            @if g.unread_threads > 0 { span.wf-unread title="Unread threads" { (g.unread_threads) } }
                            @if g.needs_action > 0 { mark.wf-needs-action title="Need action" { (g.needs_action) } }
                        }
                        time datetime=(g.latest_at) { (fmt_time(g.latest_at)) }
                        (group_actions(&g.key))
                    }
                }
            }
        }
    }
}

/// `GET /groups/threads`.
pub fn group_threads(key: &str, rows: &[ThreadInfo]) -> Markup {
    let title = rows
        .iter()
        .find_map(|t| t.group.as_ref().map(|g| g.title.clone()))
        .unwrap_or_else(|| key.to_string());
    html! {
        div.wf-stack-view data-key=(key) {
            (group_actions(key))
            (thread_list(&title, rows, "Nothing in this stack."))
        }
    }
}

/// `GET /needs-action`.
pub fn needs_action(rows: &[ThreadInfo]) -> Markup {
    thread_list("Needs action", rows, "Nothing needs your action.")
}

/// `GET /labels`.
pub fn labels(list: &[LabelSummary]) -> Markup {
    html! {
        section.wf-labels-view {
            h2 { "Labels" }
            button hx-post="/labels/refresh" hx-target="closest section" hx-swap="outerHTML" { "Refresh from Gmail" }
            @if list.is_empty() { p.wf-empty { "No labels." } }
            ul {
                @for l in list {
                    li.wf-label data-label=(l.name) {
                        a href={"/labels/threads?label=" (url_escape(&l.name))}
                            hx-get={"/labels/threads?label=" (url_escape(&l.name))} hx-target="#list" {
                            span.wf-title { (l.name) }
                            span.wf-count { (l.threads) }
                            @if l.unread_threads > 0 { span.wf-unread { (l.unread_threads) } }
                        }
                    }
                }
            }
        }
    }
}

/// `GET /labels/threads`.
pub fn label_threads(label: &str, rows: &[ThreadInfo]) -> Markup {
    thread_list(label, rows, "No threads with this label.")
}

/// `GET|POST /threads/:id/labels`.
pub fn thread_labels(gm_thrid: i64, labels: &[String], available: &[String]) -> Markup {
    let url = format!("/threads/{gm_thrid}/labels");
    let list_id = format!("wf-label-options-{gm_thrid}");
    html! {
        div.wf-thread-labels data-gm-thrid=(gm_thrid) {
            ul {
                @for l in labels {
                    li {
                        (l)
                        form hx-post=(url) hx-target="closest .wf-thread-labels" hx-swap="outerHTML" {
                            input type="hidden" name="label" value=(l);
                            input type="hidden" name="op" value="remove";
                            button type="submit" aria-label={"Remove label " (l)} { "×" }
                        }
                    }
                }
            }
            form hx-post=(url) hx-target="closest .wf-thread-labels" hx-swap="outerHTML" {
                input type="text" name="label" list=(list_id) placeholder="Add label" required;
                input type="hidden" name="op" value="add";
                datalist id=(list_id) { @for l in available { option value=(l) {} } }
                button type="submit" { "Add" }
            }
        }
    }
}

/// `GET /spam` and spam actions.
pub fn spam(rows: &[SpamRow]) -> Markup {
    let now = crate::db::now_unix();
    html! {
        section.wf-spam {
            header.list-head {
                div {
                    h1 { "Spam " span.list-n { (rows.len()) } }
                    p.muted { (help::spam().subtitle) }
                }
                button.btn.btn-sm hx-post="/spam/refresh" hx-target="closest section" hx-swap="outerHTML" { "Fetch from Gmail" }
            }
            @if rows.is_empty() {
                (empty_state("spam", &help::spam().empty.0, &help::spam().empty.1))
            }
            ol.spam-list {
                @for r in rows {
                    @let who = if r.from_name.is_empty() { &r.from_addr } else { &r.from_name };
                    li.wf-spam-message.spam-row data-gm-msgid=(r.gm_msgid) {
                        span.lead { (avatar(who, &r.from_addr)) }
                        span.sender { (who) }
                        span.line {
                            span.subject { (subject(&r.subject)) }
                            span.snippet { (r.snippet) }
                        }
                        (time_el(r.received_at, now))
                        span.spam-actions {
                            button.btn.btn-sm hx-post={"/spam/" (r.gm_msgid) "/not-spam"} hx-target="closest section" hx-swap="outerHTML" { "Not spam" }
                            button.btn.btn-sm.btn-ghost.btn-danger hx-post={"/spam/" (r.gm_msgid) "/delete"} hx-target="closest section" hx-swap="outerHTML" { "Delete" }
                        }
                    }
                }
            }
        }
    }
}

fn field_name(c: &Condition) -> String {
    match c.field {
        Field::From => "From".into(),
        Field::To => "To".into(),
        Field::Subject => "Subject".into(),
        Field::ListId => "List-ID".into(),
        Field::Header => format!("Header {}", c.header.as_deref().unwrap_or("")),
        Field::GroupKey => "Stack".into(),
        Field::HasLabel => "Label".into(),
        Field::Kind => "Kind".into(),
    }
}

fn op_text(op: Op, negate: bool) -> &'static str {
    match (op, negate) {
        (Op::Contains, false) => "contains",
        (Op::Contains, true) => "does not contain",
        (Op::Equals, false) => "is",
        (Op::Equals, true) => "is not",
        (Op::Regex, false) => "matches",
        (Op::Regex, true) => "does not match",
        (Op::StartsWith, false) => "starts with",
        (Op::StartsWith, true) => "does not start with",
        (Op::EndsWith, false) => "ends with",
        (Op::EndsWith, true) => "does not end with",
        (Op::NotContains, false) => "does not contain",
        (Op::NotContains, true) => "contains",
        (Op::IsEmpty, false) => "is empty",
        (Op::IsEmpty, true) => "is not empty",
        (Op::NotEmpty, false) => "is not empty",
        (Op::NotEmpty, true) => "is empty",
    }
}

fn action_chip(a: &Action) -> Markup {
    html! {
        @match a {
            Action::AddLabel { label } => span.chip.chip-label { "Label " (label) },
            Action::RemoveLabel { label } => span.chip.chip-info { "Remove label " (label) },
            Action::Archive => span.chip { "Archive" },
            Action::Move { container } => span.chip { "Move to " (label(*container)) },
            Action::MarkRead => span.chip { "Mark read" },
            Action::SetNeedsAction { value: true } => span.chip.chip-needs { "Flag needs you" },
            Action::SetNeedsAction { value: false } => span.chip { "Clear flag" },
            Action::MoveToDev => span.chip { "Move to Dev" },
            Action::KeepNewest => span.chip { "Keep newest" },
            Action::Delete => span.chip { "Delete" },
            Action::DeleteAfter { days } => span.chip { "Delete after " (days) " days" },
        }
    }
}

/// One smart rule: readable summary plus the `data-rule` JSON the editor island reads.
pub fn smart_rule(r: &SmartRule) -> Markup {
    let data = serde_json::json!({
        "id": r.id, "name": r.name, "enabled": r.enabled,
        "conditions": r.conditions, "actions": r.actions,
    })
    .to_string();
    let (kw, join) = match r.conditions.mode {
        MatchMode::All => ("If all of", "and"),
        MatchMode::Any => ("If any of", "or"),
    };
    let btn = "btn btn-sm btn-ghost";
    html! {
        li.wf-rule.rule data-id=(r.id) data-enabled=(r.enabled) data-position=(r.position) data-rule=(data) {
            div.rule-main {
                h2 { (r.name) @if !r.enabled { " " span.chip.chip-info { "Off" } } }
                p.rule-if {
                    span.rule-kw { (kw) }
                    @for (i, c) in r.conditions.conditions.iter().enumerate() {
                        " "
                        @if i > 0 { span.rule-kw { (join) } " " }
                        span.cond { b { (field_name(c)) } " " (op_text(c.op, c.negate)) @if !matches!(c.op, Op::IsEmpty | Op::NotEmpty) { " " q { (c.value) } } }
                    }
                }
                p.rule-then {
                    span.rule-kw { "Then" }
                    @for a in &r.actions { " " (action_chip(a)) }
                }
            }
            div.rule-actions {
                form hx-post={"/smart-rules/" (r.id) "/enabled"} hx-target="closest li" hx-swap="outerHTML" {
                    input type="hidden" name="value" value=(if r.enabled { "false" } else { "true" });
                    button class=(btn) type="submit" { (if r.enabled { "Disable" } else { "Enable" }) }
                }
                form hx-post={"/smart-rules/" (r.id) "/apply"} hx-target="next .wf-apply-result" hx-swap="outerHTML" {
                    input type="hidden" name="dry_run" value="true";
                    button class=(btn) type="submit" { "Dry run" }
                }
                form hx-post={"/smart-rules/" (r.id) "/apply"} hx-target="next .wf-apply-result" hx-swap="outerHTML" {
                    button class=(btn) type="submit" { "Apply to existing mail" }
                }
                button class=(btn) type="button" data-rule-edit { "Edit" }
                button class=(btn) hx-delete={"/smart-rules/" (r.id)} hx-target="closest .wf-rules"
                    hx-swap="outerHTML" hx-confirm={"Delete rule " (r.name) "?"} { "Delete" }
            }
            div.wf-apply-result {}
        }
    }
}

/// `GET /smart-rules`: the Rules page (smart rules tab).
pub fn smart_rules(list: &[SmartRule], from_mail: Option<&str>) -> Markup {
    html! {
        section #smart-rules.wf-rules.pane-page {
            header.pane-head {
                (back_button())
                div.pane-title {
                    h1 { "Rules" }
                    p.muted { "Smart rules run on new mail, top to bottom. Every matching rule applies." }
                }
                a.btn.btn-ghost href="#rules-runs" hx-get="/rules/runs" hx-target="#pane" { "Rule log" }
                button.btn.btn-primary type="button" data-rule-new { "New rule" }
            }
            div.suggest-slot hx-get="/suggestions" hx-trigger="load" hx-swap="innerHTML" {}
            nav.tabs {
                a.tab aria-current="page" { "Smart rules" }
                a.tab href="#sender-rules" hx-get="/rules" hx-target="#pane" { "Sender rules" }
            }
            @if let Some(json) = from_mail {
                div.rule-editor data-island="rule-editor" data-from-mail=(json) {}
            } @else {
                div.rule-editor data-island="rule-editor" hidden {}
            }
            @if list.is_empty() {
                (empty_state("rules", "No smart rules yet", "Create one: conditions on the left, actions on the right, and a dry run before you save."))
            }
            ol.rule-list { @for r in list { (smart_rule(r)) } }
        }
    }
}

/// Dry-run / apply outcome.
pub fn apply_result(r: &ApplyResult) -> Markup {
    html! {
        div.wf-apply-result.rule-result data-dry-run=(r.dry_run) data-matched=(r.matched) data-changed=(r.changed) {
            p {
                strong { (r.matched) } @if r.matched == 1 { " conversation matches" } @else { " conversations match" }
                @if !r.dry_run { ", " strong { (r.changed) } " changed" }
                "."
            }
            @if !r.sample.is_empty() {
                ol.rule-sample {
                    @for t in &r.sample {
                        li { span.subject { (subject(&t.thread.subject)) } span.snippet { (t.thread.snippet) } }
                    }
                }
            }
        }
    }
}

/// Short status message.
pub fn note(msg: &str) -> Markup {
    html! { p.wf-note role="status" { (msg) } }
}
