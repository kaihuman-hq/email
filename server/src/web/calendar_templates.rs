//! Calendar shell for `#list`: the root `section#calendar` with its data attributes and the
//! toolbar. The grid itself is rendered in the browser (`web/src/calendar/`).

use maud::{Markup, html};

use super::empty;
use super::templates::icon;

/// What the shell shows besides the toolbar.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// Calendar disabled in the config.
    NotConfigured,
    /// Enabled, nothing connected and no feed.
    NotConnected,
    /// Feed or legacy token: events but no editing.
    ReadOnly,
    Connected,
}

pub fn page(view: &str, date: &str, mode: Mode, can_connect: bool) -> Markup {
    if mode == Mode::NotConfigured {
        return html! {
            (empty::basic("calendar", "Calendar is off", "Set [calendar] enabled = true, public_origin and the Google secrets (docs/security/owner-steps.md, \"v18 calendar\")."))
        };
    }
    let writable = mode == Mode::Connected;
    let connected = mode == Mode::Connected;
    html! {
        section #calendar data-view=(view) data-date=(date) data-writable=(writable) data-connected=(connected) {
            header.cal-toolbar {
                button.btn.btn-sm type="button" data-cal="today" title="Today (t)" { "Today" }
                button.btn.btn-ghost.btn-sm type="button" data-cal="prev" aria-label="Previous (k)" title="Previous (k)" { "\u{2039}" }
                button.btn.btn-ghost.btn-sm type="button" data-cal="next" aria-label="Next (j)" title="Next (j)" { "\u{203a}" }
                span.cal-title data-cal-title aria-live="polite" {}
                div.cal-seg role="group" aria-label="View" {
                    @for (v, l, k) in [("day", "Day", "d"), ("week", "Week", "w"), ("month", "Month", "m")] {
                        button.btn.btn-sm type="button" data-cal-view=(v) aria-pressed=(view == v) title={(l) " (" (k) ")"} { (l) }
                    }
                }
                button.btn.btn-primary.btn-sm type="button" data-cal="new" disabled[!writable] title="New event (c)" { "New" kbd { "c" } }
                input.cal-quick type="text" data-cal-quick placeholder="Quick add: Lunch tomorrow 12 at Cafe" disabled[!writable]
                    aria-label="Quick add (q)" autocomplete="off" maxlength="300";
                span.cal-sync data-cal-sync title="Sync state" {}
            }
            @if !writable {
                div.cal-banner role="note" {
                    (icon("calendar"))
                    span { "Connect Google Calendar to edit" }
                    @if can_connect {
                        a.btn.btn-sm href="/calendar/connect" { "Connect" }
                    }
                }
            }
            div.cal-error hidden role="alert" {
                (empty::basic("calendar", "Google Calendar could not be reached", "Your events are safe; this is a temporary problem."))
                button.btn.btn-sm type="button" data-cal="retry" { "Retry" }
            }
            div.cal-body data-cal-body {}
        }
    }
}
