//! Markup for compose extras: scheduled list, scheduled toast, snippets page, unsubscribe button.

use maud::{Markup, html};

use super::compose_extra::ScheduledRow;
use super::templates::{back_button, empty_state, time_el};

pub fn scheduled_page(rows: &[ScheduledRow], now: i64) -> Markup {
    html! {
        section #scheduled.pane-page data-island="compose-extra" {
            header.pane-head {
                (back_button())
                div.pane-title {
                    h1 { "Scheduled" }
                    p.muted { "Messages waiting to be sent. Cancel one to keep it unsent." }
                }
            }
            @if rows.is_empty() {
                (empty_state("send", "Nothing scheduled", "Pick a time in the Send menu while composing."))
            } @else {
                ul.sched-list {
                    @for r in rows {
                        li.sched-row data-id=(r.id) {
                            div.sched-main {
                                span.sched-to { (r.to.join(", ")) }
                                span.sched-subject { (if r.subject.is_empty() { "(no subject)" } else { r.subject.as_str() }) }
                            }
                            span.sched-when { (time_el(r.send_at, now)) }
                            span.sched-actions {
                                button.btn.btn-sm type="button" data-sched="send-now" { "Send now" }
                                button.btn.btn-sm.btn-ghost type="button" data-sched="cancel" { "Cancel" }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Confirmation after scheduling (no undo countdown; the Scheduled page can still cancel).
pub fn scheduled_toast(send_at: i64, now: i64) -> Markup {
    html! {
        div.toast role="status" data-island="compose-extra" data-scheduled-toast {
            span.toast-body {
                "Scheduled for " (time_el(send_at, now)) " "
                button type="button" hx-get="/outbox/scheduled" hx-target="#pane" { "View" }
            }
        }
    }
}

/// Compose footer control: "Send: now / in 1 hour / …" (presets are filled in by the island,
/// the browser knows the time zone) plus the hidden `send_at` the island sets.
pub fn send_later() -> Markup {
    html! {
        span.send-later data-island="compose-extra" {
            label { "Send " select aria-label="Send time" { option value="now" selected { "now" } option value="custom" { "custom…" } } }
            input type="text" data-when-input hidden placeholder="3h, fri 9, 2026-12-24" aria-label="Custom send time" autocomplete="off";
            span.muted.small data-when-note {}
            input type="hidden" name="send_at" value="";
        }
    }
}
