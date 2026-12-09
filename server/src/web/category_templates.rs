//! Markup of the sender categories view (`GET /categories`): filter tabs, search box and one
//! row per sender with the ten category buttons. The browser side owns the keys.

use maud::{Markup, html};

use super::category_routes::ViewQuery;
use super::templates::{empty_state, icon, url_escape};
use crate::db::categories::{Category, Counts, SenderList, SenderRow, is_free_mail};

/// Tab values in display order: (value, label, icon).
fn tabs() -> Vec<(&'static str, &'static str, Option<&'static str>)> {
    let mut t = vec![
        ("", "All", None),
        ("none", "Uncategorized", None),
        ("auto", "Auto only", None),
    ];
    t.extend(
        Category::ALL
            .iter()
            .map(|c| (c.id(), c.label(), Some(c.icon()))),
    );
    t
}

fn tab_count(v: &str, n: &Counts) -> usize {
    match v {
        "" => n.all,
        "none" => n.none,
        "auto" => n.auto,
        id => id
            .parse::<Category>()
            .ok()
            .and_then(|c| n.by_category.get(&c).copied())
            .unwrap_or(0),
    }
}

fn tab_url(v: &str, q: &str) -> String {
    page_url(v, q, None)
}

fn page_url(v: &str, q: &str, offset: Option<usize>) -> String {
    let mut params = Vec::new();
    if !v.is_empty() {
        params.push(format!("cat={v}"));
    }
    if !q.trim().is_empty() {
        params.push(format!("q={}", url_escape(q.trim())));
    }
    if let Some(o) = offset {
        params.push(format!("offset={o}"));
    }
    if params.is_empty() {
        "/categories".into()
    } else {
        format!("/categories?{}", params.join("&"))
    }
}

fn filter_bar(q: &ViewQuery, n: &Counts, oob: bool) -> Markup {
    html! {
        nav #cat-filter.cat-filter aria-label="Filter by category" hx-swap-oob=[oob.then_some("true")] {
            @for (v, text, ico) in tabs() {
                @let url = tab_url(v, &q.q);
                a.cat-tab href="#categories" data-cat-filter=(v) hx-get=(url) hx-target="#list" hx-push-url="false"
                    aria-current=[(q.cat == v).then_some("page")] {
                    @if let Some(i) = ico { (icon(i)) }
                    span.cat-tab-label { (text) }
                    span.count { (tab_count(v, n)) }
                }
            }
        }
    }
}

fn row(r: &SenderRow) -> Markup {
    let free = is_free_mail(&r.domain);
    let who = if r.name.trim().is_empty() {
        r.addr.as_str()
    } else {
        r.name.as_str()
    };
    html! {
        li.cat-row data-addr=(r.addr) data-domain=(r.domain)
            data-cat=(r.current.map(|c| c.category.id()).unwrap_or(""))
            data-source=(r.current.map(|c| c.source.as_str()).unwrap_or(""))
            data-suggest=(r.suggestion.map(|c| c.id()).unwrap_or(""))
            data-freemail=[free.then_some("1")] {
            label.pick-hit { input type="checkbox" name="pattern" value=(r.addr) aria-label={"Select " (r.addr)}; }
            // No name: the address shows once (v23 S1: less text per row).
            span.cat-who { span.cat-name { (who) } @if who != r.addr { span.cat-addr { (r.addr) } } }
            span.cat-n title="emails" { (r.count) }
            span.cat-current {
                @if let Some(c) = r.current {
                    // fix3: a hue dot (CSS), not the inline SVG icon: fewer elements to style on `g c`.
                    span.chip.chip-cat.cat-dot data-cat=(c.category.id()) { (c.category.label()) }
                    span.cat-src { (c.source.label()) }
                } @else {
                    span.muted title="Uncategorized" aria-label="Uncategorized" { "\u{2013}" }
                }
            }
            // fix3: filled from `template#cat-set-tpl` on the cursor / hovered row (`categories.ts`),
            // so 100 rows do not paint 1000 masked buttons.
            span.cat-set role="group" aria-label="Set category" {}
            @if !free {
                button.cat-domain type="button" data-set-domain title={"Apply to @" (r.domain) " (Shift+digit)"} { "@" (r.domain) }
            }
            a.cat-mail href={"#search?q=from:" (r.addr)} { "Mail" }
        }
    }
}

/// The ten category buttons, once per page; `aria-pressed` is set on the copy from the row's
/// `data-cat` / `data-source`.
fn set_template() -> Markup {
    html! {
        template #cat-set-tpl {
            @for c in Category::ALL {
                button.cat-btn type="button" data-set=(c.id()) title={(c.label()) " (" (c.key()) ")"}
                    aria-pressed="false" {}
            }
        }
    }
}

/// `li.cat-more`: loads the next page when it comes into view (`next` = its offset).
fn tail(q: &ViewQuery, next: Option<usize>) -> Markup {
    html! {
        @if let Some(n) = next {
            li.cat-more hx-get=(page_url(&q.cat, &q.q, Some(n))) hx-trigger="intersect once"
                hx-swap="outerHTML" hx-target="this" role="presentation" {
                span.muted { "Loading more senders…" }
            }
        }
    }
}

/// A tail answer (`?offset=n`): the next rows and the following tail.
pub fn rows(q: &ViewQuery, list: &SenderList, next: Option<usize>) -> Markup {
    html! { @for r in &list.rows { (row(r)) } (tail(q, next)) }
}

/// The list part (`#cat-body` content): hidden view fields and the rows or an empty state.
/// With `oob` the filter bar rides along as an out-of-band swap so its counts stay fresh.
pub fn body(q: &ViewQuery, list: &SenderList, next: Option<usize>, oob: bool) -> Markup {
    html! {
        form #cat-form {
            input type="hidden" name="cat" value=(q.cat);
            input type="hidden" name="q" value=(q.q);
            @if list.rows.is_empty() {
                @if list.counts.all == 0 {
                    (empty_state("categories", "No senders yet", "Senders show up here as mail arrives."))
                } @else {
                    (empty_state("categories", "No senders match", "Pick another category or clear the search."))
                }
            } @else {
                ul.cat-list { (rows(q, list, next)) }
            }
        }
        @if oob { (filter_bar(q, &list.counts, true)) }
    }
}

pub fn page(q: &ViewQuery, list: &SenderList, next: Option<usize>) -> Markup {
    html! {
        section #categories.cat-page data-view="categories" {
            header.cat-head {
                h1 { "Categories" }
                p.muted { "Keys 1\u{2013}9 and 0 set a sender, Shift+digit the whole domain, a accepts the suggestion, u clears." }
            }
            (filter_bar(q, &list.counts, false))
            form.cat-search role="search" {
                input #cat-q.input type="search" name="q" value=(q.q) placeholder="Search sender ( / )"
                    aria-label="Search senders" autocomplete="off"
                    hx-get="/categories" hx-target="#cat-body" hx-trigger="input changed delay:250ms"
                    hx-include="[name=cat]";
                input type="hidden" name="cat" value=(q.cat);
            }
            div #cat-body { (body(q, list, next, false)) }
            (set_template())
        }
    }
}
