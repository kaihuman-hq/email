//! Search results chip bar (docs/workflow-api.md, "Search"): sort, quick filters and the
//! container picker. Every control is a link to `/search?q=<edited query>`, so the query text
//! (and the URL / hash built from it) stays the only state.

use maud::{Markup, html};

use super::templates::{icon, url_escape};
use crate::db::search_query::{Cond, Query, Sort, key_value, parse_age, set_key, toggle};

/// A quick-filter chip: label, operator, operators it replaces, chord key, `data-f` token.
struct Chip {
    label: &'static str,
    op: &'static str,
    partners: &'static [&'static str],
    key: &'static str,
    token: &'static str,
    tip: &'static str,
}

const CHIPS: [Chip; 5] = [
    Chip {
        label: "Unread",
        op: "is:unread",
        partners: &["is:read"],
        key: "u",
        token: "unread",
        tip: "Only unread conversations",
    },
    Chip {
        label: "Attachments",
        op: "has:attachment",
        partners: &[],
        key: "a",
        token: "attach",
        tip: "Only mail with attachments",
    },
    Chip {
        label: "From me",
        op: "from:me",
        partners: &[],
        key: "m",
        token: "me",
        tip: "Only mail I sent",
    },
    Chip {
        label: "7 days",
        op: "newer_than:7d",
        partners: &["newer_than:30d"],
        key: "7",
        token: "7d",
        tip: "Last 7 days",
    },
    Chip {
        label: "30 days",
        op: "newer_than:30d",
        partners: &["newer_than:7d"],
        key: "3",
        token: "30d",
        tip: "Last 30 days",
    },
];

/// `in:` choices of the picker: (value, label). `""` = the default (no trash or spam).
pub const PLACES: [(&str, &str); 12] = [
    ("", "All mail"),
    ("inbox", "Inbox"),
    ("screener", "Screener"),
    ("needs-answer", "Needs answer"),
    ("waiting", "Waiting"),
    ("feed", "Feed"),
    ("records", "Records"),
    ("done", "Done"),
    ("sent", "Sent"),
    ("trash", "Trash"),
    ("spam", "Spam"),
    ("anywhere", "Anywhere (incl. trash, spam)"),
];

pub fn url(q: &str) -> String {
    format!("/search?q={}", url_escape(q))
}

fn chip_on(parsed: &Query, c: &Chip) -> bool {
    match c.op {
        "is:unread" => parsed.has(&Cond::Unread),
        "has:attachment" => parsed.has(&Cond::HasAttachment),
        "from:me" => parsed.has(&Cond::From("me".into())),
        op => op
            .strip_prefix("newer_than:")
            .and_then(parse_age)
            .is_some_and(|s| parsed.has(&Cond::NewerThan(s))),
    }
}

/// The query without anything the bar manages (Clear).
pub fn cleared(q: &str) -> String {
    let mut out = set_key(&set_key(q, "sort", None), "in", None);
    for c in &CHIPS {
        if out.split_whitespace().any(|t| t.eq_ignore_ascii_case(c.op)) {
            out = toggle(&out, c.op, &[]);
        }
    }
    out
}

/// The chip row under the results header. `f` then a key: `s` sort, `u`/`a`/`m`/`7`/`3`
/// chips, `i` place, `x` clear.
pub fn bar(q: &str, parsed: &Query) -> Markup {
    let cur = parsed.sort;
    let place = key_value(q, "in").unwrap_or_default();
    let place_known = PLACES.iter().any(|(v, _)| *v == place);
    let clear = cleared(q);
    let active = clear.trim() != q.trim();
    html! {
        nav.filters.sfilters aria-label="Sort and filter (f)" data-filters="" data-search-q=(q) {
            span.sgroup role="group" aria-label="Sort" {
                span.slabel { "Sort" }
                @for s in Sort::ALL {
                    @let target = if s == Sort::Best { None } else { Some(s.token()) };
                    button.fchip.seg type="button" aria-pressed=(s == cur)
                        data-f=[(s == cur.next()).then_some("sort")]
                        hx-get=(url(&set_key(q, "sort", target))) hx-target="#list"
                        title={"Sort: " (s.label()) (if s == Sort::Best && !parsed.has_text() { " (needs words; else newest)" } else { "" }) " (f s cycles)"} {
                        (s.label())
                    }
                }
            }
            span.ssep aria-hidden="true" {}
            @for c in &CHIPS {
                @let on = chip_on(parsed, c);
                button.fchip type="button" aria-pressed=(on) data-f=(c.token)
                    hx-get=(url(&toggle(q, c.op, c.partners))) hx-target="#list"
                    title={(c.tip) " · " (c.op) " (f " (c.key) ")"} {
                    (c.label) kbd { (c.key) }
                }
            }
            label.splace title="Where to search · in: (f i)" {
                (icon("grid"))
                select.fsel name="q" data-f="in" hx-get="/search" hx-trigger="change" hx-target="#list" aria-label="Where to search" {
                    @if !place_known {
                        option value=(q) selected { "in:" (place) }
                    }
                    @for (v, label) in PLACES {
                        @let next = set_key(q, "in", (!v.is_empty()).then_some(v));
                        option value=(next) selected[place_known && place == v] { (label) }
                    }
                }
                kbd { "i" }
            }
            @if active {
                button.fchip.fchip-clear type="button" data-f="clear" hx-get=(url(&clear)) hx-target="#list" title="Clear sort and filters (f x)" {
                    (icon("x")) "Clear" kbd { "x" }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::search_query::parse;

    fn render(q: &str) -> String {
        bar(q, &parse(q)).into_string()
    }

    #[test]
    fn chips_edit_the_query() {
        let h = render("invoice");
        assert!(
            h.contains(
                r#"aria-pressed="false" data-f="unread" hx-get="/search?q=invoice%20is%3Aunread""#
            ),
            "{h}"
        );
        assert!(h.contains(r#"data-search-q="invoice""#), "{h}");
        // Best is the default: Newest is next for `f s`.
        assert!(
            h.contains(
                r#"aria-pressed="false" data-f="sort" hx-get="/search?q=invoice%20sort%3Anewest""#
            ),
            "{h}"
        );
        assert!(!h.contains(r#"data-f="clear""#));

        let h = render("invoice is:unread newer_than:30d sort:oldest");
        assert!(
            h.contains(r#"aria-pressed="true" data-f="unread" hx-get="/search?q=invoice%20newer_than%3A30d%20sort%3Aoldest""#),
            "{h}"
        );
        assert!(
            h.contains(r#"aria-pressed="false" data-f="7d" hx-get="/search?q=invoice%20is%3Aunread%20sort%3Aoldest%20newer_than%3A7d""#),
            "{h}"
        );
        assert!(
            h.contains(r#"data-f="clear" hx-get="/search?q=invoice""#),
            "{h}"
        );
        // Picking Best (the default) drops `sort:`.
        assert!(h.contains(r#"hx-get="/search?q=invoice%20is%3Aunread%20newer_than%3A30d""#));
    }

    #[test]
    fn place_picker() {
        let h = render("x in:feed");
        assert!(
            h.contains(r#"<option value="x in:feed" selected>Feed</option>"#),
            "{h}"
        );
        assert!(h.contains(r#"<option value="x">All mail</option>"#), "{h}");
        assert!(
            h.contains(r#"<option value="x in:trash">Trash</option>"#),
            "{h}"
        );
        let h = render("x in:archive");
        assert!(h.contains(r#"selected>in:archive</option>"#), "{h}");
        assert_eq!(cleared("a in:feed is:unread sort:oldest b"), "a b");
    }
}
