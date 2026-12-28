//! Overview grid for big screens (`GET /overview`): Needs answer, Waiting, one card with Feed
//! and Records as tabs, and To do at once. Each quadrant is a compact list of ordinary thread rows, so the row actions and keys of
//! the single lists work unchanged; the browser side (`web/src/overview.ts`) moves between
//! quadrants and remembers the wide-screen default.

use axum::Router;
use axum::extract::State;
use axum::routing::get;
use maud::{Markup, html};

use super::error::AppResult;
use super::routes::{fill_sender_counts, my_addrs, row_meta};
use super::templates::{self, RowMeta, icon, label};
use super::{AppState, empty, help};
use crate::db::threads::{self, ThreadRow};
use crate::db::{Container, DbResult, thread_state};

/// Container quads in reading order: top-left, top-right, then the Feed | Records tab card
/// (bottom-left); To do (bottom-right) follows them.
pub const QUADS: [Container; 4] = [
    Container::NeedsAnswer,
    Container::Waiting,
    Container::Feed,
    Container::PaperTrail,
];
/// Top-level items per quadrant (a stack counts once; v22: 12, was 40); "All N" opens the full list.
const ITEMS: usize = 12;
/// Threads read per quadrant so stacks fill up before the item cap (v22: 60, was 200).
const FETCH: i64 = 60;
/// The two tabs of the bottom-left card; the browser (`overview.ts`) shows the remembered one.
const TABS: [(&str, &str); 2] = [("feed", "Feed"), ("paper-trail", "Records")];

pub fn router() -> Router<AppState> {
    Router::new().route("/overview", get(overview))
}

pub struct Quad {
    /// `data-quad` / `data-container`: a container name or `todo`.
    pub key: &'static str,
    pub title: &'static str,
    pub icon: &'static str,
    pub open: String,
    pub go: &'static str,
    pub empty: (String, String),
    pub total: i64,
    pub rows: Vec<(ThreadRow, RowMeta)>,
    /// Stack rows like the container view (To do rows stay flat, as in `/view/todos`).
    pub stacked: bool,
}

impl Quad {
    fn of(c: Container, total: i64, rows: Vec<(ThreadRow, RowMeta)>) -> Self {
        Quad {
            key: c.as_str(),
            title: label(c),
            icon: c.as_str(),
            open: format!("/containers/{}", c.as_str()),
            go: empty::go_key(c),
            empty: help::container(c).empty,
            total,
            rows,
            stacked: true,
        }
    }
}

/// Feed / Records tab control; `totals` in `TABS` order.
fn tabs(active: &str, totals: [i64; 2]) -> Markup {
    html! {
        div.quad-tabs role="tablist" aria-label="Feed or Records" {
            @for ((k, name), n) in TABS.iter().zip(totals) {
                button.quad-tab type="button" role="tab" data-quad-tab=(k) aria-selected=(*k == active)
                    title={"Show " (name) " (\\)"} {
                    (name) @if n > 0 { " " span.list-n { (n) } }
                }
            }
        }
    }
}

/// Items a card draws at once (a card shows about four at 1440 x 900). The rest wait in a template
/// until the card needs them (`web/src/later.ts`): scrolled, focused, or not filled by these.
const FOLD: usize = 5;

fn quad(q: &Quad, now: i64, tab: Option<[i64; 2]>) -> Markup {
    let shown = q.rows.len() as i64; // threads, stacks expanded
    // The second tab starts hidden; the browser swaps them by the remembered choice.
    let hidden = tab.is_some() && q.key == TABS[1].0;
    html! {
        section.quad data-quad=(q.key) data-tab=[tab.map(|_| "fr")] hidden[hidden] aria-label=(q.title) {
            header.quad-head {
                (icon(q.icon))
                @if let Some(t) = tab { (tabs(q.key, t)) } @else {
                    h2 { (q.title) @if q.total > 0 { " " span.list-n { (q.total) } } }
                }
                button.btn.btn-ghost.btn-sm.quad-open type="button" hx-get=(q.open) hx-target="#list"
                    title={"Open " (q.title) " (" (q.go) ")"} { "Open" kbd { (q.go) } }
            }
            @if q.rows.is_empty() {
                div.quad-empty {
                    span.empty-icon aria-hidden="true" { (icon(q.icon)) }
                    p.empty-title { (q.empty.0) }
                    p.muted { (q.empty.1) }
                }
            }
            ul.quad-list data-container=(q.key) {
                // Items below the card's fold wait in `<template data-later>` until the first
                // paint is on screen (`web/src/later.ts`).
                (templates::list_items_folded(&q.rows, q.key, q.stacked, now, false, FOLD))
            }
            @if q.total > shown && shown > 0 {
                button.quad-more type="button" hx-get=(q.open) hx-target="#list" { "All " (q.total) " in " (q.title) }
            }
        }
    }
}

pub fn page(quads: &[Quad], screener: i64, sweep: i64) -> Markup {
    let now = crate::db::now_unix();
    html! {
        header.list-head.ov-head {
            div {
                h1 { "Overview" }
                p.muted { "Your lists at once. " kbd { "[" } " " kbd { "]" } " or " kbd { "Tab" } " switch list, " kbd { "j" } " " kbd { "k" } " move inside it." }
            }
            span.ov-tools {
                button.btn.btn-sm.sweep-link type="button" hx-get="/sweep" hx-target="#list" hx-push-url="false"
                    title="Sweep: clear open mail in batches (g q)" {
                    (icon("sweep")) span { "Sweep" }
                    @if sweep > 0 { " " span.count aria-label={(sweep) " batches"} { (sweep) } }
                }
                @if screener > 0 {
                    button.fact type="button" hx-get="/containers/screener" hx-target="#list" title="Go to Screener (g s)" {
                        (icon("screener")) span { strong { (screener) } " new in Screener" }
                    }
                }
                button.btn.btn-ghost.btn-sm.ov-default type="button" data-overview-default aria-pressed="false"
                    title="Open the overview first on wide screens (1600px and up). Remembered in this browser." {
                    span.ov-check aria-hidden="true" { (icon("check")) } "Start here on wide screens"
                }
            }
        }
        div.overview {
            @for q in quads {
                @let tab = TABS.iter().any(|(k, _)| *k == q.key).then(|| tab_totals(quads));
                (quad(q, now, tab))
            }
        }
    }
}

fn tab_totals(quads: &[Quad]) -> [i64; 2] {
    TABS.map(|(k, _)| quads.iter().find(|q| q.key == k).map_or(0, |q| q.total))
}

fn load(c: &rusqlite::Connection, me: &[String]) -> DbResult<(Vec<Quad>, i64)> {
    let counts = threads::container_counts(c)?;
    let n = |k: Container| counts.iter().find(|(x, _)| *x == k).map_or(0, |(_, n)| *n);
    let mut quads = Vec::new();
    for container in QUADS {
        let mut rows = threads::list_container(c, container, FETCH, 0)?
            .into_iter()
            .map(|t| {
                let m = row_meta(c, me, t.gm_thrid)?;
                Ok((t, m))
            })
            .collect::<DbResult<Vec<_>>>()?;
        fill_sender_counts(c, me, &mut rows)?;
        let rows = templates::take_items(rows, ITEMS);
        quads.push(Quad::of(container, n(container), rows));
    }
    // To do: the rows of `/view/todos` (`data-container="todo"`, so row actions behave as there).
    let mut rows = thread_state::todo_threads(c, FETCH)?
        .into_iter()
        .map(|mut t| {
            t.container = "todo".into();
            let m = row_meta(c, me, t.gm_thrid)?;
            Ok((t, m))
        })
        .collect::<DbResult<Vec<_>>>()?;
    fill_sender_counts(c, me, &mut rows)?;
    quads.push(Quad {
        key: "todo",
        title: "To do",
        icon: "todo",
        open: "/view/todos".into(),
        go: "g t",
        empty: (
            "Nothing to do".into(),
            "Press t on a conversation to keep it as a to-do.".into(),
        ),
        total: thread_state::todo_counts(c)?.0,
        rows: templates::take_items(rows, ITEMS),
        stacked: false,
    });
    Ok((quads, n(Container::Screener)))
}

async fn overview(State(s): State<AppState>) -> AppResult<Markup> {
    let me = my_addrs(&s);
    let (quads, screener, sweep) =
        s.db.call(move |c| {
            let (q, n) = load(c, &me)?;
            let sweep = super::sweep_count::open_batches(c, crate::db::now_unix(), &me)?;
            Ok((q, n, sweep))
        })
        .await?;
    Ok(page(&quads, screener, sweep))
}
