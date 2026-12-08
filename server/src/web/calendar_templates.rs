//! Calendar shell for `#list`: the root `section#calendar` with its data attributes and the
//! connect / read-only / error banners. The toolbar (`.cal-bar`) and the grid are rendered in the
//! browser (`web/src/calendar/view.ts`), so there is exactly one toolbar.

use maud::{Markup, html};

use super::empty;
use super::templates::icon;

/// What the shell shows besides the banners.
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
