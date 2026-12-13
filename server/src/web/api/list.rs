//! `GET /api/v1/list/{view}?after=&asof=&n=&stack=`: one page of a view as [`Item`]s.
//!
//! Container views page by keyset (`next` = `<at>.<id>`, `asof` = message watermark of page 1),
//! stacks are real [`Item::Stack`]s that never split across pages. `todos`, `set-aside` and
//! `snoozed` page by position (`next` = number of rows already sent). `stack=<key>` lists that
//! stack's threads of the view, flat.

use axum::Json;
use axum::extract::{Path, Query, State};
use rusqlite::params;
use serde::Deserialize;

use super::conv::{self, ApiError, ApiResult};
use super::model::ListPage;
use crate::db::filters::ListFilter;
use crate::db::keyset::Cursor;
use crate::db::threads::{THREAD_COLS, ThreadRow};
use crate::db::{Container, thread_state};
use crate::web::AppState;
use crate::web::routes::my_addrs;

const DEFAULT_N: i64 = 40;
const MAX_N: i64 = 60;
/// Largest stack answered in one go.
const STACK_MAX: i64 = 300;

#[derive(Deserialize, Default)]
pub struct ListQuery {
    #[serde(default)]
    after: String,
    #[serde(default)]
    asof: Option<String>,
    #[serde(default)]
    n: Option<i64>,
    #[serde(default)]
    stack: Option<String>,
}

pub async fn list(
    State(s): State<AppState>,
    Path(view): Path<String>,
    Query(q): Query<ListQuery>,
) -> ApiResult<Json<ListPage>> {
    let n = q.n.unwrap_or(DEFAULT_N).clamp(1, MAX_N);
    let me = my_addrs(&s);
    let kind = match view.as_str() {
        "todos" | "set-aside" | "snoozed" => Kind::Parked,
        v => Kind::Container(
            v.parse::<Container>()
                .map_err(|_| ApiError::bad("bad_view", format!("unknown view {v}")))?,
        ),
    };
    let after = if q.after.is_empty() {
        None
    } else {
        Some(q.after.clone())
    };
    let asof = match q.asof.as_deref() {
        None | Some("") => None,
        Some(a) => Some(
            a.parse::<i64>()
                .map_err(|_| ApiError::bad("bad_asof", "bad asof"))?,
        ),
    };
    let cursor = match (&kind, &after) {
        (Kind::Container(_), Some(a)) => {
            Some(Cursor::parse(a).ok_or_else(|| ApiError::bad("bad_after", "bad after cursor"))?)
        }
        _ => None,
    };
    let offset: i64 = match (&kind, &after) {
        (Kind::Parked, Some(a)) => a
            .parse()
            .map_err(|_| ApiError::bad("bad_after", "bad after cursor"))?,
        _ => 0,
    };
    let stack = q.stack.clone().filter(|k| !k.is_empty());
    let page =
        s.db.call(move |c| {
            let total = conv::counts(c)?.get(&view).map_or(0, |x| x.total);
            if let Some(key) = stack {
                let sql_c = match &kind {
                    Kind::Container(ct) => Some(ct.as_str()),
                    Kind::Parked => None,
                };
                let mut st = c.prepare(&format!(
                    "SELECT {THREAD_COLS} FROM threads t
                     WHERE t.group_key = ?1 AND t.trashed_at IS NULL
                       AND (?2 IS NULL OR t.container = ?2)
                     ORDER BY t.last_message_at DESC, t.gm_thrid DESC LIMIT ?3"
                ))?;
                let list = st
                    .query_map(params![key, sql_c, STACK_MAX], ThreadRow::from_row)?
                    .collect::<Result<Vec<_>, _>>()?;
                let rows = conv::load_rows(c, &me, list)?;
                let total = rows.len() as i64;
                return Ok(ListPage {
                    items: conv::items(c, &rows, false)?,
                    next: None,
                    asof: asof.unwrap_or(0).to_string(),
                    total,
                });
            }
            match kind {
                Kind::Container(ct) => {
                    // A page can be empty when all its rows belong to stacks shown before:
                    // read on (bounded) so the app never gets an empty page with a `next`.
                    let mut cur = cursor;
                    let mut pg;
                    let mut tries = 0;
                    loop {
                        pg = thread_state::container_page_at(
                            c,
                            ct,
                            &ListFilter::none(),
                            n,
                            0,
                            cur,
                            asof,
                        )?;
                        tries += 1;
                        if !pg.rows.is_empty() || !pg.more || tries >= 8 {
                            break;
                        }
                        cur = pg.next;
                    }
                    let rows = conv::load_rows(c, &me, pg.rows)?;
                    Ok(ListPage {
                        items: conv::items(c, &rows, ct != Container::Screener)?,
                        next: pg.more.then(|| pg.next.map(|x| x.param())).flatten(),
                        asof: pg.asof.to_string(),
                        total,
                    })
                }
                Kind::Parked => {
                    let want = offset + n + 1;
                    let all = match view.as_str() {
                        "todos" => thread_state::todo_threads(c, want)?,
                        "set-aside" => thread_state::pinned_threads(c, want)?,
                        _ => thread_state::snoozed_threads(c, want)?,
                    };
                    let more = all.len() as i64 > offset + n;
                    let list: Vec<ThreadRow> = all
                        .into_iter()
                        .skip(offset as usize)
                        .take(n as usize)
                        .collect();
                    let sent = offset + list.len() as i64;
                    let rows = conv::load_rows(c, &me, list)?;
                    Ok(ListPage {
                        items: conv::items(c, &rows, false)?,
                        next: more.then(|| sent.to_string()),
                        asof: "0".into(),
                        total,
                    })
                }
            }
        })
        .await?;
    Ok(Json(page))
}

enum Kind {
    Container(Container),
    Parked,
}
