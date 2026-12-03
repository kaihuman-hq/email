//! Markup of the sender rules view: filter bar, optional domain groups, bulk bar.

use maud::{Markup, html};

use super::rules_routes::ViewQuery;
use super::templates::{back_button, empty_state, fmt_time, label, url_escape};
use crate::db::rules::{SenderRule, domain_counts_of, group_by_domain};

fn row(r: &SenderRule) -> Markup {
    html! {
        tr {
            td.pick { label.pick-hit { input type="checkbox" name="pattern" value=(r.pattern) aria-label={"Select " (r.pattern)}; } }
            td { code { (r.pattern) } }
            td { span class={"chip chip-" (r.action.as_str())} { (r.action.as_str()) } }
            td { (label(r.target_container)) }
            td.nowrap { (fmt_time(r.created_at)) }
            td.right {
                button.btn.btn-ghost.btn-sm type="button" hx-delete={"/rules/" (url_escape(&r.pattern))}
                    hx-target="#pane" hx-confirm={"Delete rule " (r.pattern) "?"} { "Delete" }
            }
        }
    }
}

fn table(rules: &[SenderRule]) -> Markup {
    html! {
        div.table-wrap {
            table.rules {
                thead { tr { th.pick {} th { "Pattern" } th { "Action" } th { "Container" } th { "Added" } th { span.sr-only { "Actions" } } } }
                tbody { @for r in rules { (row(r)) } }
            }
        }
    }
}

/// The list part (`#rules-body`): bulk bar plus the table or the domain groups.
pub fn rules_body(q: &ViewQuery, shown: Vec<SenderRule>, total: usize) -> Markup {
    let n = shown.len();
    html! {
        form #rules-bulk.rules-bulk hx-post="/rules/bulk" hx-target="#pane" {
            input type="hidden" name="q" value=(q.q);
            input type="hidden" name="domain" value=(q.domain);
            input type="hidden" name="filter" value=(q.decision);
            input type="hidden" name="group" value=(q.group);
            @if shown.is_empty() {
                @if total == 0 {
                    (empty_state("rules", "No rules yet", "Allow or block senders in the Screener and they'll show up here."))
                } @else {
                    (empty_state("rules", "No rules match", "Change or clear the filters to see more."))
                }
            } @else {
                div.rules-bar role="group" aria-label="Bulk actions" {
                    label.rules-all { input type="checkbox" data-rules-all aria-label="Select all shown"; " Select all " (n) }
                    span.muted.small data-rules-count aria-live="polite" {}
                    span.rules-bar-actions {
                        select name="decision" aria-label="New decision" {
                            option value="allow" { "Allow" }
                            option value="block" { "Block" }
                        }
                        button.btn.btn-sm type="button" hx-post="/rules/bulk" hx-target="#pane"
                            hx-vals=r#"{"action":"set"}"# data-rules-sel disabled { "Change decision" }
                        button.btn.btn-ghost.btn-sm type="button" hx-post="/rules/bulk" hx-target="#pane"
                            hx-vals=r#"{"action":"delete"}"# hx-confirm="Delete the selected rules?" data-rules-sel disabled { "Delete" }
                    }
                }
                @if q.group == "domain" {
                    @for (domain, rules) in group_by_domain(shown) {
                        details.rules-group open {
                            summary {
                                input type="checkbox" data-rules-group aria-label={"Select " (domain)};
                                " " strong { (domain) } " " span.muted { "(" (rules.len()) ")" }
                            }
                            (table(&rules))
                        }
                    }
                } @else {
                    (table(&shown))
                }
            }
        }
    }
}

/// Whole page: header, tabs, filter bar and the list.
pub fn rules_page(q: &ViewQuery, shown: Vec<SenderRule>, all: &[SenderRule]) -> Markup {
    let domains = domain_counts_of(all);
    html! {
        section #rules.pane-page {
            header.pane-head {
                (back_button())
                div.pane-title {
                    h1 { "Rules" }
                    p.muted { "Decisions from the Screener. Delete a rule to screen that sender again." }
                }
            }
            nav.tabs {
                a.tab href="#smart-rules" hx-get="/smart-rules" hx-target="#pane" { "Smart rules" }
                a.tab aria-current="page" { "Sender rules" }
            }
            @if !all.is_empty() {
                form.rules-filter hx-get="/rules" hx-target="#rules-body" hx-swap="innerHTML"
                    hx-trigger="input changed delay:250ms from:#rules-q, change" role="search" {
                    input #rules-q.input type="search" name="q" value=(q.q) placeholder="Search address or name ( / )"
                        aria-label="Search rules" autocomplete="off";
                    select name="domain" aria-label="Domain" {
                        option value="" { "All domains" }
                        @for (d, n) in &domains {
                            option value=(d) selected[*d == q.domain.trim_start_matches('@')] { (d) " (" (n) ")" }
                        }
                    }
                    select name="decision" aria-label="Decision" {
                        option value="" { "Any decision" }
                        option value="allow" selected[q.decision == "allow"] { "Allow" }
                        option value="block" selected[q.decision == "block"] { "Block" }
                    }
                    label.rules-grp { input type="checkbox" name="group" value="domain" checked[q.group == "domain"]; " Group by domain" }
                }
            }
            div #rules-body { (rules_body(q, shown, all.len())) }
        }
    }
}
