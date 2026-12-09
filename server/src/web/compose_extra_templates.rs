//! Markup for compose extras: scheduled list, scheduled toast, snippets page, unsubscribe button.

use maud::{Markup, html};

use super::compose_extra::{FailedRow, ScheduledRow};
use super::templates::{back_button, empty_state, time_el};
use crate::db::snippets::Snippet;

pub fn scheduled_page(rows: &[ScheduledRow], failed: &[FailedRow], now: i64) -> Markup {
    html! {
        section #scheduled.pane-page data-island="compose-extra" {
            header.pane-head {
                (back_button())
                div.pane-title {
                    h1 { "Scheduled" }
                    p.muted { "Messages waiting to be sent. Cancel one to keep it unsent." }
                }
            }
            @if !failed.is_empty() {
                h2.sched-h { "Send failed" }
                ul.sched-list {
                    @for f in failed { (failed_row(f)) }
                }
            }
            @if rows.is_empty() {
                @if failed.is_empty() {
                    (empty_state("send", "Nothing scheduled", "Pick a time in the Send menu while composing."))
                }
            } @else {
                @if !failed.is_empty() { h2.sched-h { "Scheduled" } }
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

/// One "Send failed" row: a refused send (Edit and resend, Discard; files kept) or a
/// delivered mail not filed in Gmail's Sent (Retry files it; never re-sent). v21 WP-E.
fn failed_row(f: &FailedRow) -> Markup {
    let id = &f.row.id;
    html! {
        li.sched-row.sched-failed.(if f.not_filed { "sched-not-filed" } else { "sched-refused" }) data-id=(id) {
            div.sched-main {
                @if f.not_filed { span.sched-kind { "Sent, but not filed in Gmail" } }
                span.sched-to { (f.row.to.join(", ")) }
                span.sched-subject { (if f.row.subject.is_empty() { "(no subject)" } else { f.row.subject.as_str() }) }
                @if !f.files.is_empty() {
                    span.sched-files.muted.small { (super::templates::icon("clip")) " " (f.files.join(", ")) }
                }
                @if f.not_filed {
                    span.sched-error.muted { "Delivered; the copy in Sent failed: " (f.error) }
                } @else {
                    span.sched-error.muted { (f.error) }
                }
            }
            span.sched-actions {
                @if f.not_filed {
                    button.btn.btn-sm type="button" hx-post={"/outbox/" (id) "/refile"} hx-target="#pane" hx-swap="innerHTML"
                        title="File the delivered mail in Gmail's Sent again (it is not re-sent)" { "Retry" }
                } @else {
                    button.btn.btn-sm type="button" hx-get={"/outbox/" (id) "/resend"} hx-target="#pane" hx-swap="innerHTML"
                        title="Open it in compose with its recipients, text and files" { "Edit and resend" }
                    button.btn.btn-sm.btn-ghost type="button" data-sched="discard" { "Discard" }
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

/// `GET /snippets`: list with delete buttons plus an add/edit form.
pub fn snippets_page(list: &[Snippet]) -> Markup {
    html! {
        section #snippets.pane-page data-island="compose-extra" {
            header.pane-head {
                (back_button())
                div.pane-title {
                    h1 { "Snippets" }
                    p.muted {
                        "Type " code { ";name" } " and Space in a message to insert the text. "
                        code { "{first}" } " is the first recipient's first name, " code { "{date}" } " today's date."
                    }
                }
            }
            form.snip-form hx-post="/snippets" hx-target="#pane" hx-swap="innerHTML" {
                input type="text" name="name" placeholder="name" required maxlength="32" pattern="[A-Za-z0-9_\\-]{1,32}" autocomplete="off" aria-label="Snippet name";
                textarea name="body" rows="4" maxlength="8192" required placeholder="Text to insert" aria-label="Snippet text" {}
                button.btn.btn-primary type="submit" { "Save snippet" }
            }
            @if list.is_empty() {
                (empty_state("note", "No snippets yet", "Save text you type often and expand it with ;name in the composer."))
            } @else {
                ul.snip-list {
                    @for s in list {
                        li.snip-row data-name=(s.name) {
                            div.snip-main {
                                code { ";" (s.name) }
                                pre.snip-body { (s.body) }
                            }
                            span.sched-actions {
                                button.btn.btn-sm.btn-ghost type="button" data-snip="edit" { "Edit" }
                                button.btn.btn-sm.btn-ghost type="button"
                                    hx-delete={"/snippets/" (s.name)} hx-target="#pane" hx-swap="innerHTML" { "Delete" }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Small button in the thread view; the click is handled by `islands/compose-extra.ts`.
pub fn unsubscribe_button(thrid: i64) -> Markup {
    html! {
        button.btn.btn-sm.btn-ghost.unsub type="button" data-unsub=(thrid) title="Unsubscribe from this sender (U)" { "Unsubscribe" }
    }
}

/// HTML answer of `POST /threads/{id}/unsubscribe`.
pub fn unsubscribed(method: &str, url: Option<&str>) -> Markup {
    html! {
        p.note role="status" {
            @match (method, url) {
                ("link", Some(u)) => {
                    "Moved to Done. Finish on the sender's page: "
                    a href=(u) target="_blank" rel="noopener noreferrer" { "open unsubscribe page" }
                }
                ("mailto", _) => { "Unsubscribe request sent. Moved to Done." }
                _ => { "Unsubscribed. Moved to Done." }
            }
        }
    }
}

/// Compose footer control: "Send: now / in 1 hour / …" (presets are filled in by the island,
/// the browser knows the time zone) plus the hidden `send_at` the island sets.
pub fn send_later() -> Markup {
    html! {
        span.send-later data-island="compose-extra" {
            label.when title="When to send (Ctrl/⌘ Shift ↵)" {
                (super::templates::icon("clock"))
                select aria-label="When to send" { option value="now" selected { "Now" } option value="custom" { "Pick a time…" } }
            }
            input type="text" data-when-input hidden placeholder="3h, fri 9, 2026-12-24" aria-label="Custom send time" autocomplete="off";
            span.muted.small data-when-note {}
            input type="hidden" name="send_at" value="";
        }
    }
}
