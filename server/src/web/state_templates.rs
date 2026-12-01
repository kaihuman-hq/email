//! Markup for thread state (docs/workflow-api.md, "Thread state"): the chips under an open
//! thread and the list views. Times use `time[data-ts]` so the browser shows them locally.

use maud::{Markup, html};

use super::templates::time_el;
use crate::db::thread_state::ThreadState;

/// Chips of the thread's state, each with a button that clears it. Empty when nothing is set.
pub fn chips(id: i64, st: &ThreadState, now: i64) -> Markup {
    let target = "closest .state-slot";
    html! {
        @if let Some(at) = st.snoozed_until {
            span.chip.chip-state data-state="snoozed" {
                "Snoozed until " (time_el(at, now)) " "
                button.chip-x type="button" title="Unsnooze" aria-label="Unsnooze"
                    hx-post={"/threads/" (id) "/unsnooze"} hx-target=(target) hx-swap="innerHTML" { "×" }
            }
        }
    }
}

pub fn snoozed_blurb() -> &'static str {
    "Out of the way until they wake up. Press h on a conversation to snooze it."
}
