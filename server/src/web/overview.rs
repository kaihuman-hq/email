//! Overview grid for big screens (`GET /overview`): Needs answer, Waiting, Feed and Records at
//! once. Each quadrant is a compact list of ordinary thread rows, so the row actions and keys of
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
use crate::db::{Container, DbResult};

/// Reading order: top-left, top-right, bottom-left, bottom-right.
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

pub fn router() -> Router<AppState> {
    Router::new().route("/overview", get(overview))
}

pub struct Quad {
    pub container: Container,
    pub total: i64,
    pub rows: Vec<(ThreadRow, RowMeta)>,
}

fn quad(q: &Quad, now: i64) -> Markup {
    let c = q.container;
    let h = help::container(c);
    let open = format!("/containers/{}", c.as_str());
    let shown = q.rows.len() as i64; // threads, stacks expanded
    html! {
        section.quad data-quad=(c.as_str()) aria-label=(label(c)) {
            header.quad-head {
                (icon(c.as_str()))
                h2 { (label(c)) @if q.total > 0 { " " span.list-n { (q.total) } } }
                button.btn.btn-ghost.btn-sm.quad-open type="button" hx-get=(open) hx-target="#list"
                    title={"Open " (label(c)) " (" (empty::go_key(c)) ")"} { "Open" kbd { (empty::go_key(c)) } }
            }
            @if q.rows.is_empty() {
                div.quad-empty {
                    span.empty-icon aria-hidden="true" { (icon(c.as_str())) }
                    p.empty-title { (h.empty.0) }
                    p.muted { (h.empty.1) }
                }
            }
            ul.quad-list data-container=(c.as_str()) {
                (templates::list_items(&q.rows, c.as_str(), true, now))
            }
            @if q.total > shown && shown > 0 {
                button.quad-more type="button" hx-get=(open) hx-target="#list" { "All " (q.total) " in " (label(c)) }
            }
        }
    }
}

pub fn page(quads: &[Quad], screener: i64) -> Markup {
    let now = crate::db::now_unix();
    html! {
        header.list-head.ov-head {
            div {
                h1 { "Overview" }
                p.muted { "Four lists at once. " kbd { "[" } " " kbd { "]" } " or " kbd { "Tab" } " switch list, " kbd { "j" } " " kbd { "k" } " move inside it." }
            }
            span.ov-tools {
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
            @for q in quads { (quad(q, now)) }
        }
    }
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
        quads.push(Quad {
            container,
            total: n(container),
            rows,
        });
    }
    Ok((quads, n(Container::Screener)))
}

async fn overview(State(s): State<AppState>) -> AppResult<Markup> {
    let me = my_addrs(&s);
    let (quads, screener) = s.db.call(move |c| load(c, &me)).await?;
    Ok(page(&quads, screener))
}
