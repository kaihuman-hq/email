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

/// What the results page shows besides the rows (D3): the ladder step that found them, the
/// words to highlight and, for `?gmail=1`, the outcome of the Gmail search.
#[derive(Default)]
pub struct Ctx {
    /// 1 = exact (or nothing found); 2..=4 = looser ladder step.
    pub step: u8,
    pub words: Vec<String>,
    pub gmail: Option<Gmail>,
    /// v22 WP-C: the corrected query when nothing was found ("Did you mean …?").
    pub suggest: Option<String>,
    /// fix3, ladder step 5: (typed word, word searched instead).
    pub fixed: Vec<(String, String)>,
}

/// A Gmail search outcome: threads not stored here, or the reason it failed.
pub struct Gmail {
    pub missing: usize,
    pub error: Option<String>,
}

/// Short name of a ladder step (shown after "No exact match. Showing looser matches.").
pub fn step_name(step: u8) -> &'static str {
    match step {
        2 => "words found across the conversation",
        3 => "word beginnings",
        4 => "any of the words",
        5 => "corrected spelling",
        _ => "",
    }
}

/// The notice under the results head; nothing for an exact match.
pub fn notice(step: u8) -> Markup {
    html! {
        @if step > 1 {
            p.search-notice.muted data-step=(step) {
                "No exact match. Showing looser matches."
                " Matched: " span.search-step { (step_name(step)) } "."
            }
        }
    }
}

/// Step 5 (fix3): which words were searched instead, e.g. "invocie → invoice".
pub fn fixed_notice(fixed: &[(String, String)]) -> Markup {
    html! {
        @if !fixed.is_empty() {
            p.search-notice.search-fixed.muted data-step="5" {
                "No match for the words as typed. Showing results for "
                @for (i, (from, to)) in fixed.iter().enumerate() {
                    @if i > 0 { ", " }
                    s.typed { (from) } " → " strong.fixed data-fixed=(to) { (to) }
                }
                "."
            }
        }
    }
}

/// The ladder notice plus, when nothing was found, "Did you mean <query>?" (v22 WP-C).
pub fn notices(ctx: &Ctx) -> Markup {
    html! {
        @if ctx.step == 5 { (fixed_notice(&ctx.fixed)) } @else { (notice(ctx.step)) }
        @if let Some(s) = &ctx.suggest {
            p.search-suggest {
                "Did you mean "
                a href=(format!("#search?q={}", super::templates::url_escape(s))) hx-get=(url(s)) hx-target="#list" data-suggest=(s) { (s) }
                "?"
            }
        }
    }
}

const REGIONS: [&str; 2] = [r#"<span class="subject">"#, r#"<span class="sender">"#];

fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

/// `text` (already escaped, no tags / entities) with every case-insensitive occurrence of a
/// word wrapped in `<mark>`.
fn wrap_words(text: &str, words: &[Vec<char>], out: &mut String) {
    let chars: Vec<char> = text.chars().collect();
    let low: Vec<char> = chars.iter().map(|c| lower(*c)).collect();
    let mut i = 0;
    while i < chars.len() {
        let hit = words
            .iter()
            .filter(|w| low[i..].starts_with(w))
            .map(|w| w.len())
            .max();
        match hit {
            Some(n) => {
                out.push_str("<mark>");
                out.extend(&chars[i..i + n]);
                out.push_str("</mark>");
                i += n;
            }
            None => {
                out.push(chars[i]);
                i += 1;
            }
        }
    }
}

/// Post-process a rendered row: excerpt markers (`\u{1}` / `\u{2}`, written by the search
/// SQL) become `<mark>` AFTER escaping, and `words` are wrapped inside the subject and sender
/// cells (text only: never inside tags or `&entities;`, nothing in `sr-only` spans).
pub fn mark_row(html: &str, words: &[String]) -> String {
    let html = html.replace('\u{1}', "<mark>").replace('\u{2}', "</mark>");
    let words: Vec<Vec<char>> = words
        .iter()
        .map(|w| w.chars().map(lower).collect::<Vec<_>>())
        .filter(|w| !w.is_empty())
        .collect();
    if words.is_empty() {
        return html;
    }
    let mut out = String::with_capacity(html.len() + 32);
    let (mut depth, mut skip) = (0usize, None::<usize>);
    let mut rest = html.as_str();
    while !rest.is_empty() {
        if rest.starts_with('<') {
            let end = rest.find('>').map_or(rest.len(), |e| e + 1);
            let tag = &rest[..end];
            if depth == 0 {
                if REGIONS.contains(&tag) {
                    depth = 1;
                }
            } else if tag.starts_with("<span") {
                depth += 1;
                if skip.is_none() && tag.contains("sr-only") {
                    skip = Some(depth);
                }
            } else if tag == "</span>" {
                if skip == Some(depth) {
                    skip = None;
                }
                depth -= 1;
            }
            out.push_str(tag);
            rest = &rest[end..];
        } else if rest.starts_with('&') {
            let end = rest.find(';').map_or(rest.len(), |e| e + 1);
            out.push_str(&rest[..end]);
            rest = &rest[end..];
        } else {
            let end = rest.find(['<', '&']).unwrap_or(rest.len());
            if depth > 0 && skip.is_none() {
                wrap_words(&rest[..end], &words, &mut out);
            } else {
                out.push_str(&rest[..end]);
            }
            rest = &rest[end..];
        }
    }
    out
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

    #[test]
    fn markers_become_marks_after_escaping() {
        let h = "<span class=\"snippet\">&lt;script&gt; \u{1}marmot\u{2} x</span>";
        assert_eq!(
            mark_row(h, &[]),
            "<span class=\"snippet\">&lt;script&gt; <mark>marmot</mark> x</span>"
        );
    }

    #[test]
    fn words_wrap_only_in_subject_and_sender_text() {
        let w = vec!["mueller".to_string(), "unread".to_string()];
        let h = concat!(
            r#"<span class="sender"><span class="x">Frau MUELLER</span></span>"#,
            r#"<a href="/m/mueller"><span class="subject"><span class="sr-only">Unread: </span>"#,
            r#"Re: Mueller &amp; Co mueller<b title="mueller">x</b></span></a>"#,
            r#"<span class="snippet">mueller</span>"#
        );
        let o = mark_row(h, &w);
        assert!(o.contains("Frau <mark>MUELLER</mark></span></span>"), "{o}");
        assert!(
            o.contains(r#"<span class="sr-only">Unread: </span>"#),
            "{o}"
        );
        assert!(
            o.contains("Re: <mark>Mueller</mark> &amp; Co <mark>mueller</mark><b"),
            "{o}"
        );
        assert!(o.contains(r#"title="mueller""#) && o.contains(r#"<a href="/m/mueller">"#));
        assert!(
            o.ends_with(r#"<span class="snippet">mueller</span>"#),
            "{o}"
        );
    }

    #[test]
    fn entities_are_never_split() {
        let o = mark_row(
            r#"<span class="subject">a &amp; b</span>"#,
            &["amp".to_string()],
        );
        assert_eq!(o, r#"<span class="subject">a &amp; b</span>"#);
    }

    #[test]
    fn notice_only_for_looser_steps() {
        assert!(notice(1).into_string().is_empty());
        let h = notice(3).into_string();
        assert!(
            h.contains(r#"class="search-notice muted" data-step="3""#),
            "{h}"
        );
        assert!(
            h.contains("No exact match. Showing looser matches.") && h.contains("word beginnings")
        );
    }
}
