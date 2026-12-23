//! Markup for thread state (docs/workflow-api.md, "Thread state"): the chips under an open
//! thread and the list views. Times use `time[data-ts]` so the browser shows them locally.

use maud::{Markup, html};

use super::templates::fmt_time;
use crate::db::thread_state::ThreadState;

/// A time shown in the viewer's zone with weekday and clock (`data-long`); UTC text until the
/// script runs.
fn when(ts: i64) -> Markup {
    html! { time data-ts=(ts) data-long title=(fmt_time(ts)) { (fmt_time(ts)) } }
}

/// Chips of the thread's state, each with a button that clears it. Empty when nothing is set.
pub fn chips(id: i64, st: &ThreadState) -> Markup {
    let target = "closest .state-slot";
    html! {
        @if let Some(at) = st.snoozed_until {
            span.chip.chip-state data-state="snoozed" {
                "Snoozed until " (when(at)) " "
                button.chip-x type="button" title="Unsnooze" aria-label="Unsnooze"
                    hx-post={"/threads/" (id) "/unsnooze"} hx-target=(target) hx-swap="innerHTML" { "×" }
            }
        }
        @if let Some(at) = st.remind_at {
            span.chip.chip-state data-state="reminder" {
                "Reminder " (when(at)) " "
                button.chip-x type="button" title="Clear reminder" aria-label="Clear reminder"
                    hx-post={"/threads/" (id) "/remind"} hx-vals=r#"{"at":"0"}"# hx-target=(target) hx-swap="innerHTML" { "×" }
            }
        }
        @if st.muted {
            span.chip.chip-state data-state="muted" {
                "Muted "
                button.chip-x type="button" title="Unmute" aria-label="Unmute"
                    hx-post={"/threads/" (id) "/mute"} hx-vals=r#"{"value":"false"}"# hx-target=(target) hx-swap="innerHTML" { "×" }
            }
        }
        @if st.todo {
            span.chip.chip-state data-state="todo" {
                "To do "
                button.chip-x type="button" title="Put back" aria-label="Put back"
                    hx-post={"/threads/" (id) "/todo"} hx-vals=r#"{"value":"false"}"# hx-target=(target) hx-swap="innerHTML" { "×" }
            }
        }
        @if st.pinned {
            span.chip.chip-state data-state="set-aside" {
                "Set aside "
                button.chip-x type="button" title="Put back" aria-label="Put back"
                    hx-post={"/threads/" (id) "/pin"} hx-vals=r#"{"value":"false"}"# hx-target=(target) hx-swap="innerHTML" { "×" }
            }
        }
    }
}

pub fn snoozed_blurb() -> &'static str {
    "Out of the way until they wake up. Press h on a conversation to snooze it."
}

/// Reply form row: remind me when nobody answers (`remind_days`, empty = no reminder).
pub fn remind_row() -> Markup {
    html! {
        label.row.cx-opt { span { "Follow up" }
            select name="remind_days" {
                option value="" { "No reminder" }
                option value="1" { "If no reply in 1 day" }
                option value="3" { "If no reply in 3 days" }
                option value="7" { "If no reply in 1 week" }
            }
        }
    }
}

pub fn set_aside_blurb() -> &'static str {
    "Conversations you set aside, from every container. Press s to set one aside or put it back."
}

pub fn todo_blurb() -> &'static str {
    "Your follow-ups, out of the lists. Press t to keep a conversation here or put it back."
}
