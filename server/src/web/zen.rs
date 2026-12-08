//! Zen mode across containers (`GET /zen`): every open conversation outside Done, one centered
//! column grouped by container. Rows are ordinary thread rows (each keeps its own
//! `data-container`), so the list keys and actions work unchanged; the chrome and the zen bar
//! live in the browser (`web/src/zen.ts`, `zen.css`).

use axum::Router;
use axum::extract::State;
use axum::routing::get;
use maud::{Markup, html};

use super::AppState;
use super::error::AppResult;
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
/// Rows per container.
const ROWS: i64 = 200;

pub fn router() -> Router<AppState> {
    Router::new().route("/zen", get(zen))
}

type Group = (Container, Vec<(ThreadRow, RowMeta)>);

pub fn page(groups: &[Group]) -> Markup {
    let now = crate::db::now_unix();
    html! {
        header.list-head.zen-head {
            div { h1 { "Everything but Done" } }
        }
        div #threads data-container="" data-zen-all {
            @for (c, rows) in groups {
                section.zen-group data-zen-group=(c.as_str()) {
                    h2.zen-group-head { (icon(c.as_str())) (label(*c)) }
                    ul { (templates::list_items(rows, c.as_str(), false, now)) }
                }
            }
        }
    }
}

fn load(c: &rusqlite::Connection, me: &[String]) -> DbResult<Vec<Group>> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for container in GROUPS {
        let mut rows = threads::list_container(c, container, ROWS, 0)?
            .into_iter()
            .filter(|t| seen.insert(t.gm_thrid))
            .map(|t| {
                let m = row_meta(c, me, t.gm_thrid)?;
                Ok((t, m))
            })
            .collect::<DbResult<Vec<_>>>()?;
        if rows.is_empty() {
            continue;
        }
        fill_sender_counts(c, me, &mut rows)?;
        out.push((container, rows));
    }
    Ok(out)
}

async fn zen(State(s): State<AppState>) -> AppResult<Markup> {
    let me = my_addrs(&s);
    let groups = s.db.call(move |c| load(c, &me)).await?;
    Ok(page(&groups))
}
