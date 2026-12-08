//! One source of truth for helper copy: sidebar tooltips, list subtitles, empty states.

use maud::{Markup, html};

use crate::db::Container;

/// Copy for one view.
#[derive(Debug, Clone)]
pub struct Help {
    /// Sidebar `title`: "Name: one sentence".
    pub tooltip: String,
    /// List header line.
    pub subtitle: String,
    /// Empty state: (title, body).
    pub empty: (String, String),
}

fn mk(tooltip: String, subtitle: &str, title: &str, body: &str) -> Help {
    Help {
        tooltip,
        subtitle: subtitle.into(),
        empty: (title.into(), body.into()),
    }
}

/// Display name of a container ("Records" for the `paper-trail` container).
pub fn name(c: Container) -> &'static str {
    match c {
        Container::Screener => "Screener",
        Container::NeedsAnswer => "Needs answer",
        Container::Waiting => "Waiting",
        Container::Feed => "Feed",
        Container::PaperTrail => "Records",
        Container::Done => "Done",
    }
}

pub fn container(c: Container) -> Help {
    let n = name(c);
    let tip = |s: &str| format!("{n}: {s}");
    match c {
        Container::Screener => mk(
            tip("first-time senders wait here until you allow or block them."),
            "First-time senders wait here until you decide.",
            "No new senders",
            "When someone writes for the first time, you'll decide here whether they get in.",
        ),
        Container::NeedsAnswer => mk(
            tip("conversations waiting for your reply."),
            "Conversations waiting for your reply. Press e when done, w to wait.",
            "You're all caught up",
            "Nothing needs an answer right now. Press c to write something new.",
        ),
        Container::Waiting => mk(
            tip("conversations parked until the other side replies."),
            "Parked until they reply. Press w on a conversation to park it.",
            "Nothing pending",
            "Press w on a conversation to park it here until they reply.",
        ),
        Container::Feed => mk(
            tip("newsletters and updates to read at leisure."),
            "Newsletters and updates to read at leisure.",
            "Your feed is quiet",
            "Newsletters you allow in from the Screener land here.",
        ),
        Container::PaperTrail => mk(
            tip("receipts, confirmations and notifications you keep but don't act on."),
            "Receipts, confirmations and notifications you keep but don't act on.",
            "No records yet",
            "Receipts and confirmations land here. Press m on a conversation to move it here.",
        ),
        Container::Done => mk(
            tip("finished conversations, out of your way but searchable."),
            "Finished conversations. Still searchable.",
            "Nothing done yet",
            "Press e on a conversation to mark it done and clear it away.",
        ),
    }
}

pub fn needs_you() -> Help {
    mk(
        "Needs you: conversations you flagged, from every container.".into(),
        "Flagged across all containers. Press n to clear a flag.",
        "Nothing needs you",
        "Flag a conversation (n) and it shows up here from every container.",
    )
}

pub fn label(name: &str) -> Help {
    mk(
        format!("Label {name}: conversations you tagged {name}."),
        &format!("Conversations you tagged {name}. Press l to change labels."),
        "No conversations",
        "Press l on a conversation to add this label.",
    )
}

pub fn spam() -> Help {
    mk(
        "Spam: what Gmail caught; rescue or delete it.".into(),
        "Gmail's spam folder, newest first. Fetch to update.",
        "No spam fetched",
        "Fetch from Gmail to see what was caught.",
    )
}

pub fn rules() -> Help {
    mk(
        "Rules: sender decisions and smart rules that sort mail for you.".into(),
        "Decisions from the Screener. Delete a rule to screen that sender again.",
        "No rules yet",
        "Allow or block senders in the Screener and they'll show up here.",
    )
}

pub fn search() -> Help {
    mk(
        "Search: find synced mail by sender, subject or text (press /).".into(),
        "Matches sender, subject and text of synced mail.",
        "No local results",
        "Try fewer or different words, or search Gmail instead.",
    )
}

/// Keys of the calendar view (v18 D6): the one table behind the `?` dialog column.
pub const CALENDAR_KEYS: &[(&[&str], &str)] = &[
    (&["g", "k"], "Open the calendar"),
    (&["d", "w", "m"], "Day / Week / Month"),
    (&["t"], "Today"),
    (&["j", "k"], "Next / previous period"),
    (&["←", "→", "↑", "↓"], "Move the selection"),
    (&["Tab"], "Next event (Shift Tab: previous)"),
    (&["↵", "o"], "Open the event (month: that day)"),
    (&["e"], "Edit the selected event"),
    (&["c"], "New event at the selection"),
    (&["q"], "Quick add (\"Lunch tomorrow 12:30\")"),
    (&["#", "Del"], "Delete the selected event"),
    (
        &["y", "n", "Shift M"],
        "Reply yes / no / maybe to an invitation",
    ),
    (
        &["Shift Y", "Shift T", "Shift N"],
        "Mail list: accept / maybe / decline the invite on the row",
    ),
    (
        &["Shift C"],
        "Mail list: swap the row's hover buttons between calendar and mail",
    ),
    (&["z"], "Undo the last calendar change"),
    (&["r"], "Refresh from Google"),
    (&["Esc"], "Close the popover, clear the selection"),
    (&["Ctrl/⌘ ↵"], "Editor: save (Esc cancels)"),
];

/// The "Calendar" column of the `?` dialog.
pub fn calendar_keys() -> Markup {
    html! {
        h3 { "Calendar" }
        dl {
            @for (keys, what) in CALENDAR_KEYS {
                div {
                    dt { @for (i, k) in keys.iter().enumerate() { @if i > 0 { " " } kbd { (k) } } }
                    dd { (what) }
                }
            }
        }
    }
}

/// Marker in `web/index.html` replaced by [`calendar_keys`].
const CALENDAR_KEYS_MARK: &str = "<div hidden data-calendar-keys></div>";

/// Put the calendar key table into the shell's help dialog.
pub fn inject_calendar_keys(html: &str) -> String {
    html.replacen(CALENDAR_KEYS_MARK, &calendar_keys().into_string(), 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Container; 6] = [
        Container::Screener,
        Container::NeedsAnswer,
        Container::Waiting,
        Container::Feed,
        Container::PaperTrail,
        Container::Done,
    ];

    fn full(h: &Help) -> bool {
        !h.tooltip.is_empty()
            && !h.subtitle.is_empty()
            && !h.empty.0.is_empty()
            && !h.empty.1.is_empty()
    }

    #[test]
    fn every_view_has_copy() {
        for c in ALL {
            let h = container(c);
            assert!(full(&h), "{c:?}");
            assert!(h.tooltip.starts_with(&format!("{}: ", name(c))));
        }
        for h in [needs_you(), label("X"), spam(), rules(), search()] {
            assert!(full(&h));
        }
        assert_eq!(label("X").tooltip, "Label X: conversations you tagged X.");
    }

    #[test]
    fn records_replaces_paper_trail() {
        for h in ALL.map(container) {
            let all = format!("{} {} {} {}", h.tooltip, h.subtitle, h.empty.0, h.empty.1);
            assert!(!all.to_lowercase().contains("paper trail"));
        }
        assert_eq!(name(Container::PaperTrail), "Records");
    }

    #[test]
    fn help_lists_the_calendar_keys() {
        let html = calendar_keys().into_string();
        assert!(html.contains("<h3>Calendar</h3>"));
        for k in ["Day / Week / Month", "Today", "Quick add", "Undo the last"] {
            assert!(html.contains(k), "{k}: {html}");
        }
        assert!(html.contains("<kbd>g</kbd> <kbd>k</kbd>"));
        for (keys, what) in CALENDAR_KEYS {
            assert!(!keys.is_empty() && !what.is_empty());
        }
        let shell = format!("<dl></dl>{CALENDAR_KEYS_MARK}<p>x</p>");
        let out = inject_calendar_keys(&shell);
        assert!(out.contains("Calendar") && !out.contains("data-calendar-keys"));
    }
}
