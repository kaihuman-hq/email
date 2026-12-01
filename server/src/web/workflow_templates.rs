//! Minimal semantic markup for the workflow fragments (`workflow_routes`). Classes
//! are prefixed `wf-` and carry `data-*` hooks; styling is left to the design pass.

use maud::{Markup, html};

use super::templates::{fmt_time, url_escape};
use super::workflow_routes::ApplyResult;
use crate::db::Container;
use crate::db::smart_rules::SmartRule;
use crate::db::workflow::{GroupSummary, LabelSummary, SpamRow, ThreadInfo};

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
    html! {
        section.wf-spam {
            h2 { "Spam" " " span.wf-count { (rows.len()) } }
            button hx-post="/spam/refresh" hx-target="closest section" hx-swap="outerHTML" { "Fetch from Gmail" }
            @if rows.is_empty() { p.wf-empty { "No spam fetched." } }
            ol {
                @for r in rows {
                    li.wf-spam-message data-gm-msgid=(r.gm_msgid) {
                        span.wf-from { (if r.from_name.is_empty() { &r.from_addr } else { &r.from_name }) }
                        span.wf-subject { (subject(&r.subject)) }
                        span.wf-snippet { (r.snippet) }
                        time datetime=(r.received_at) { (fmt_time(r.received_at)) }
                        button hx-post={"/spam/" (r.gm_msgid) "/not-spam"} hx-target="closest section" hx-swap="outerHTML" { "Not spam" }
                        button hx-post={"/spam/" (r.gm_msgid) "/delete"} hx-target="closest section" hx-swap="outerHTML" { "Delete" }
                    }
                }
            }
        }
    }
}

/// One smart rule (definition shown as JSON for now).
pub fn smart_rule(r: &SmartRule) -> Markup {
    let conditions = serde_json::to_string(&r.conditions).unwrap_or_default();
    let actions = serde_json::to_string(&r.actions).unwrap_or_default();
    html! {
        li.wf-rule data-id=(r.id) data-enabled=(r.enabled) data-position=(r.position) {
            h3 { (r.name) }
            dl {
                dt { "Conditions" } dd { code { (conditions) } }
                dt { "Actions" } dd { code { (actions) } }
            }
            form hx-post={"/smart-rules/" (r.id) "/enabled"} hx-target="closest li" hx-swap="outerHTML" {
                input type="hidden" name="value" value=(if r.enabled { "false" } else { "true" });
                button type="submit" { (if r.enabled { "Disable" } else { "Enable" }) }
            }
            form hx-post={"/smart-rules/" (r.id) "/apply"} hx-target="next .wf-apply-result" {
                input type="hidden" name="dry_run" value="true";
                button type="submit" { "Dry run" }
            }
            form hx-post={"/smart-rules/" (r.id) "/apply"} hx-target="next .wf-apply-result" {
                button type="submit" { "Apply to existing mail" }
            }
            div.wf-apply-result {}
            button hx-delete={"/smart-rules/" (r.id)} hx-target="closest .wf-rules" hx-swap="outerHTML" { "Delete" }
        }
    }
}

/// `GET /smart-rules`.
pub fn smart_rules(list: &[SmartRule]) -> Markup {
    html! {
        section.wf-rules {
            h2 { "Smart rules" }
            @if list.is_empty() { p.wf-empty { "No smart rules." } }
            ol { @for r in list { (smart_rule(r)) } }
        }
    }
}

/// Dry-run / apply outcome.
pub fn apply_result(r: &ApplyResult) -> Markup {
    html! {
        div.wf-apply-result data-dry-run=(r.dry_run) data-matched=(r.matched) data-changed=(r.changed) {
            p {
                @if r.dry_run { (r.matched) " thread(s) match." }
                @else { (r.matched) " thread(s) match, " (r.changed) " changed." }
            }
            @if !r.sample.is_empty() { ol.wf-threads { @for t in &r.sample { (thread_row(t)) } } }
        }
    }
}

/// Short status message.
pub fn note(msg: &str) -> Markup {
    html! { p.wf-note role="status" { (msg) } }
}
