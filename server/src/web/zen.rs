//! Zen mode across containers (`GET /zen`): every open conversation outside Done, one centered
//! column grouped by container. Rows are ordinary thread rows (each keeps its own
//! `data-container`), so the list keys and actions work unchanged; the chrome and the zen bar
//! live in the browser (`web/src/zen.ts`, `zen.css`).

use crate::db::keyset::Cursor;
use axum::Router;
use axum::extract::{Query, State};
use axum::routing::get;
use maud::{Markup, html};

use super::AppState;
use super::error::{AppError, AppResult};
use super::routes::{fill_sender_counts, my_addrs, row_meta};
use super::templates::{self, RowMeta, icon, label};
use crate::db::threads::{self, ThreadRow};
use crate::db::{Container, DbResult};

/// Workflow order; Done is left out.
pub const GROUPS: [Container; 5] = [
    Container::Screener,
    Container::NeedsAnswer,
    Container::Waiting,
    Container::Feed,
    Container::PaperTrail,
];
/// Rows per container and page (v23 S1: was 200 at once; the rest loads from a `li.more` tail).
/// fix2: 30 (was 60): the `g z` paint from the list cache scales with rows; 30 fill two screens.
const ROWS: i64 = 30;

pub fn router() -> Router<AppState> {
    Router::new().route("/zen", get(zen))
}

/// A container's rows and whether more follow.
type Group = (Container, Vec<(ThreadRow, RowMeta)>, bool);

/// `li.more` of one zen group: `GET /zen?c=<container>&after=<cursor>&n=<loaded>` (keyset,
/// fix WP-1) when it comes into view (`intersect`: the tail sits inside a group, not directly
/// under `#threads`). `before` = rows of the group loaded ahead of this page.
fn tail(c: Container, before: i64, rows: &[(ThreadRow, RowMeta)], more: bool) -> Markup {
    let next = before + ROWS;
    let after = rows
        .last()
        .map(|(t, _)| Cursor::of(t).param())
        .unwrap_or_default();
    html! {
        @if more {
            li.more hx-get={"/zen?c=" (c.as_str()) "&after=" (after) "&n=" (next)} hx-trigger="intersect once"
                hx-swap="outerHTML" hx-target="this" data-next=(next) role="presentation" {
                span.more-text { "Loading more…" }
            }
        }
    }
}

pub fn page(groups: &[Group]) -> Markup {
    let now = crate::db::now_unix();
    html! {
        header.list-head.zen-head {
            div { h1 { "Everything but Done" } }
        }
        div #threads.threads data-container="" data-zen-all {
            @for (c, rows, more) in groups {
                section.zen-group data-zen-group=(c.as_str()) {
                    h2.zen-group-head { (icon(c.as_str())) (label(*c)) }
                    ul { (templates::list_items(rows, c.as_str(), false, now)) (tail(*c, 0, rows, *more)) }
                }
            }
        }
    }
}

/// One page of a container: up to [`ROWS`] rows from `offset` (after `after`), and whether
/// more follow.
fn rows_of(
    c: &rusqlite::Connection,
    me: &[String],
    container: Container,
    offset: i64,
    after: Option<Cursor>,
) -> DbResult<(Vec<(ThreadRow, RowMeta)>, bool)> {
    let mut list = threads::list_container_at(
        c,
        container,
        &crate::db::filters::ListFilter::none(),
        ROWS + 1,
        offset,
        after,
    )?;
    let more = list.len() as i64 > ROWS;
    list.truncate(ROWS as usize);
    let mut rows = list
        .into_iter()
        .map(|t| {
            let m = row_meta(c, me, t.gm_thrid)?;
            Ok((t, m))
        })
        .collect::<DbResult<Vec<_>>>()?;
    fill_sender_counts(c, me, &mut rows)?;
    Ok((rows, more))
}

fn load(c: &rusqlite::Connection, me: &[String]) -> DbResult<Vec<Group>> {
    let mut out = Vec::new();
    for container in GROUPS {
        let (rows, more) = rows_of(c, me, container, 0, None)?;
        if !rows.is_empty() {
            out.push((container, rows, more));
        }
    }
    Ok(out)
}

/// `?c=<container>&after=<cursor>&n=<loaded>` (or old `&offset=n`): one more page of a group
/// (rows + next tail only).
#[derive(serde::Deserialize, Default)]
struct PageQuery {
    c: Option<String>,
    #[serde(default)]
    offset: i64,
    #[serde(default)]
    after: String,
    #[serde(default)]
    n: i64,
}

async fn zen(State(s): State<AppState>, Query(q): Query<PageQuery>) -> AppResult<Markup> {
    let me = my_addrs(&s);
    let Some(name) = q.c else {
        let groups = s.db.call(move |c| load(c, &me)).await?;
        return Ok(page(&groups));
    };
    let container: Container = name
        .parse()
        .ok()
        .filter(|c| GROUPS.contains(c))
        .ok_or_else(|| AppError::bad("not a zen container"))?;
    let offset = q.offset.max(0);
    let after = if q.after.is_empty() {
        None
    } else {
        Some(Cursor::parse(&q.after).ok_or_else(|| AppError::bad("bad after cursor"))?)
    };
    let before = if after.is_some() { q.n.max(0) } else { 0 } + offset;
    let (rows, more) =
        s.db.call(move |c| rows_of(c, &me, container, offset, after))
            .await?;
    let now = crate::db::now_unix();
    Ok(html! {
        (templates::list_items(&rows, container.as_str(), false, now)) (tail(container, before, &rows, more))
    })
}
