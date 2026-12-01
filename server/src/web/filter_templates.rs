//! Quick-filter chip row under a list header (docs/workflow-api.md, "Quick filters").
//! Each chip is an `hx-get` of the current list URL with its token switched; the active set
//! lives in `?f=` and in `data-f` on the row (the client mirrors it into the address bar).

use maud::{Markup, html};

use super::templates::{empty_state, icon};
use crate::db::filters::{Filter, Filters};

/// What a list needs to render its filters: the list URL without `f`, the active filters
/// and the filtered / unfiltered thread counts.
#[derive(Debug, Clone)]
pub struct FilterBar {
    /// List URL without `f`, e.g. `/containers/feed` or `/view/label?label=Work`.
    pub base: String,
    pub filters: Filters,
    pub shown: i64,
    pub total: i64,
}

impl FilterBar {
    /// `base` with these filters (no `f` when empty).
    pub fn url(&self, f: &Filters) -> String {
        if f.is_empty() {
            return self.base.clone();
        }
        let sep = if self.base.contains('?') { '&' } else { '?' };
        format!("{}{sep}f={}", self.base, f.param())
    }

    pub fn active(&self) -> bool {
        !self.filters.is_empty()
    }
}

/// Chip label and its key in the `f` chord.
pub fn chip_text(f: Filter) -> (&'static str, &'static str) {
    match f {
        Filter::Unread => ("Unread", "u"),
        Filter::Read => ("Read", "r"),
        Filter::Attach => ("Attachment", "a"),
        Filter::Known => ("Known sender", "k"),
        Filter::Old => ("Older than 2 weeks", "o"),
        Filter::Day => ("Last 24 h", "t"),
        Filter::Needs => ("Needs you", "n"),
    }
}

fn tooltip(f: Filter) -> &'static str {
    match f {
        Filter::Unread => "Only conversations with unread mail",
        Filter::Read => "Only fully read conversations",
        Filter::Attach => "Only conversations with an attachment",
        Filter::Known => "Senders you have written to or allowed with a rule",
        Filter::Old => "Last message more than 14 days ago",
        Filter::Day => "Last message within the last 24 hours",
        Filter::Needs => "Flagged as needing you",
    }
}

/// Header count: `12 of 240` when filtered, else the plain count (none when zero).
pub fn count(bar: &FilterBar) -> Markup {
    html! {
        @if bar.active() {
            " " span.list-n title="Matching of all in this view" { (bar.shown) " of " (bar.total) }
        } @else if bar.total > 0 {
            " " span.list-n { (bar.total) }
        }
    }
}

/// The chip row. Press `f`, then a chip's letter (`x` / `0` clears).
pub fn chips(bar: &FilterBar) -> Markup {
    html! {
        nav.filters aria-label="Quick filters (f)" data-filters=(bar.filters.param()) data-base=(bar.base) {
            @for f in Filter::ALL {
                @let on = bar.filters.has(f);
                @let (text, key) = chip_text(f);
                button.fchip type="button" aria-pressed=(on) data-f=(f.token()) hx-get=(bar.url(&bar.filters.toggled(f)))
                    hx-target="#list" title={(tooltip(f)) " (f " (key) ")"} {
                    (text) kbd { (key) }
                }
            }
            @if bar.active() {
                button.fchip.fchip-clear type="button" data-f="clear" hx-get=(bar.base) hx-target="#list" title="Clear filters (f x)" {
                    (icon("x")) "Clear" kbd { "x" }
                }
            }
        }
    }
}

/// Empty list because of the filters.
pub fn empty(bar: &FilterBar) -> Markup {
    html! {
        (empty_state("search", "Nothing matches these filters", "Turn a filter off or clear them all."))
        div.empty-actions {
            button.btn.btn-ghost type="button" hx-get=(bar.base) hx-target="#list" { "Clear filters" }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(base: &str, f: &str) -> FilterBar {
        FilterBar {
            base: base.into(),
            filters: Filters::parse(f),
            shown: 3,
            total: 9,
        }
    }

    #[test]
    fn urls_keep_other_params() {
        let b = bar("/view/label?label=A%20B", "unread");
        assert_eq!(b.url(&b.filters), "/view/label?label=A%20B&f=unread");
        assert_eq!(b.url(&Filters::default()), "/view/label?label=A%20B");
        let b = bar("/containers/feed", "");
        assert_eq!(b.url(&Filters::parse("day")), "/containers/feed?f=day");
    }

    #[test]
    fn chips_show_pressed_state_and_count() {
        let h = chips(&bar("/containers/feed", "attach")).into_string();
        assert!(
            h.contains(r#"aria-pressed="true" data-f="attach" hx-get="/containers/feed""#),
            "{h}"
        );
        assert!(
            h.contains(
                r#"aria-pressed="false" data-f="unread" hx-get="/containers/feed?f=unread,attach""#
            ),
            "{h}"
        );
        assert!(h.contains(r#"data-filters="attach""#), "{h}");
        assert!(h.contains("<kbd>u</kbd>"), "{h}");
        assert!(h.contains(r#"data-f="clear""#), "{h}");
        assert!(!chips(&bar("/x", "")).into_string().contains("clear"));
        assert!(count(&bar("/x", "unread")).into_string().contains("3 of 9"));
        assert!(!count(&bar("/x", "")).into_string().contains(" of "));
    }
}
