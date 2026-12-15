//! `GET /api/v1/list/{view}?after=&asof=&n=&stack=`: one page of a view as [`Item`]s.
//!
//! Container views page by keyset (`next` = `<at>.<id>`, `asof` = message watermark of page 1),
//! stacks are real [`Item::Stack`]s that never split across pages. `todos`, `set-aside` and
//! `snoozed` page by position (`next` = number of rows already sent). `stack=<key>` lists that
//! stack's threads of the view, flat.
//!
//! Mobile v2 views `spam`, `trash`, `needs-you`, `sent`, `label` (`?l=`) and `project` (`?p=`) are flat
//! (no stacks) and page by keyset like containers.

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
    /// Label of the `label` view.
    #[serde(default)]
    l: Option<String>,
    /// Project name of the `project` view.
    #[serde(default)]
    p: Option<String>,
}

pub async fn list(
    State(s): State<AppState>,
    Path(view): Path<String>,
    Query(q): Query<ListQuery>,
) -> ApiResult<Json<ListPage>> {
    let n = q.n.unwrap_or(DEFAULT_N).clamp(1, MAX_N);
    let me = my_addrs(&s);
    if let Some(f) = Flat::of(&view, &q)? {
        return flat(&s, f, &q.after, n, me).await;
    }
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

/// A flat v2 view.
enum Flat {
    Spam,
    Trash,
    NeedsYou,
    Label(String),
    Project(String),
    Sent,
}

impl Flat {
    fn of(view: &str, q: &ListQuery) -> ApiResult<Option<Self>> {
        let need = |v: &Option<String>, k: &str| -> ApiResult<String> {
            v.as_deref()
                .map(str::trim)
                .filter(|x| !x.is_empty())
                .map(str::to_string)
                .ok_or_else(|| ApiError::bad("bad_request", format!("missing {k}")))
        };
        Ok(Some(match view {
            "spam" => Self::Spam,
            "trash" => Self::Trash,
            "needs-you" => Self::NeedsYou,
            "sent" => Self::Sent,
            "label" => Self::Label(need(&q.l, "l")?),
            "project" => Self::Project(need(&q.p, "p")?),
            _ => return Ok(None),
        }))
    }
}

/// One page of a flat view: `n` threads after the keyset cursor.
async fn flat(
    s: &AppState,
    f: Flat,
    after: &str,
    n: i64,
    me: Vec<String>,
) -> ApiResult<Json<ListPage>> {
    let cursor = if after.is_empty() {
        None
    } else {
        Some(Cursor::parse(after).ok_or_else(|| ApiError::bad("bad_after", "bad after cursor"))?)
    };
    let page =
        s.db.call(move |c| {
            use crate::db::{projects, trash, workflow as wf};
            let none = ListFilter::none();
            let label_rows = |c: &rusqlite::Connection, label: &str| -> crate::db::DbResult<_> {
                let rows = wf::label_threads_after(c, label, &none, n + 1, cursor)?;
                let total = wf::count_label_threads(c, label, &none)?;
                Ok(Some((rows.into_iter().map(|i| i.thread).collect(), total)))
            };
            let found: Option<(Vec<ThreadRow>, i64)> = match &f {
                Flat::Spam => return spam_page(c, &me, cursor, n).map(Some),
                Flat::Sent => return sent_page(c, &me, cursor, n).map(Some),
                Flat::Trash => Some((
                    trash::list_after(c, false, cursor, n + 1)?,
                    trash::count(c, false)?,
                )),
                Flat::NeedsYou => Some((
                    wf::needs_action_threads_after(c, &none, n + 1, cursor)?
                        .into_iter()
                        .map(|i| i.thread)
                        .collect(),
                    wf::count_needs_action(c, &none)?,
                )),
                Flat::Label(l) => label_rows(c, l)?,
                Flat::Project(p) => match projects::find(c, p)? {
                    Some(name) => label_rows(c, &projects::label_of(&name))?,
                    None => None,
                },
            };
            let Some((mut list, total)) = found else {
                return Ok(None);
            };
            let more = list.len() as i64 > n;
            list.truncate(n as usize);
            let next = more
                .then(|| list.last().map(|t| Cursor::of(t).param()))
                .flatten();
            let rows = conv::load_rows(c, &me, list)?;
            Ok(Some(ListPage {
                items: conv::items(c, &rows, false)?,
                next,
                asof: "0".into(),
                total,
            }))
        })
        .await?
        .ok_or_else(|| ApiError::not_found("no such project"))?;
    Ok(Json(page))
}

/// Sent: threads with a message from me, newest sent first; `at` = my newest message there,
/// `to` = its recipients, the cursor pages on that time.
fn sent_page(
    c: &rusqlite::Connection,
    me: &[String],
    cursor: Option<Cursor>,
    n: i64,
) -> crate::db::DbResult<ListPage> {
    use super::model::Item;
    use crate::db::sent;
    let mut list = sent::list_after(c, me, cursor, n + 1)?;
    let total = sent::count(c, me)?;
    let more = list.len() as i64 > n;
    list.truncate(n as usize);
    let next = more
        .then(|| list.last().map(|r| r.cursor().param()))
        .flatten();
    let rows = conv::load_rows(c, me, list.iter().map(|r| r.thread.clone()).collect())?;
    let mut items = conv::items(c, &rows, false)?;
    for (item, r) in items.iter_mut().zip(&list) {
        if let Item::Thread(t) = item {
            t.at = r.sent_at;
            t.to = conv::recipients(&r.to, me);
        }
    }
    Ok(ListPage {
        items,
        next,
        asof: "0".into(),
        total,
    })
}

/// Spam: threads reported here (trashed toward Gmail's Spam, not yet moved) merged with the last
/// Gmail Spam snapshot (one entry per thread, its newest message), newest first.
fn spam_page(
    c: &rusqlite::Connection,
    me: &[String],
    cursor: Option<Cursor>,
    n: i64,
) -> crate::db::DbResult<ListPage> {
    use super::model::{Item, State, Thread};
    use crate::db::{trash, workflow as wf};
    let local = trash::list_after(c, true, None, i64::MAX)?;
    let known: std::collections::HashSet<i64> = local.iter().map(|t| t.gm_thrid).collect();
    // Snapshot rows come newest first: the first row of a thread is its newest message.
    let mut snap: Vec<(wf::SpamRow, i64)> = Vec::new();
    for r in wf::list_spam(c)? {
        if known.contains(&r.gm_thrid) {
            continue;
        }
        match snap.iter_mut().find(|(s, _)| s.gm_thrid == r.gm_thrid) {
            Some((_, k)) => *k += 1,
            None => snap.push((r, 1)),
        }
    }
    enum Src {
        Local(ThreadRow),
        Snap(wf::SpamRow, i64),
    }
    let mut all: Vec<(Cursor, Src)> = local
        .into_iter()
        .map(|t| (Cursor::of(&t), Src::Local(t)))
        .chain(snap.into_iter().map(|(r, k)| {
            (
                Cursor {
                    at: r.received_at,
                    id: r.gm_thrid,
                },
                Src::Snap(r, k),
            )
        }))
        .collect();
    all.sort_by_key(|(k, _)| std::cmp::Reverse((k.at, k.id)));
    let total = all.len() as i64;
    let mut page: Vec<(Cursor, Src)> = all
        .into_iter()
        .filter(|(k, _)| cursor.is_none_or(|c| (k.at, k.id) < (c.at, c.id)))
        .take(n as usize + 1)
        .collect();
    let more = page.len() as i64 > n;
    page.truncate(n as usize);
    let next = more.then(|| page.last().map(|(k, _)| k.param())).flatten();
    let mut items = Vec::with_capacity(page.len());
    for (_, src) in page {
        items.push(match src {
            Src::Local(t) => {
                let rows = conv::load_rows(c, me, vec![t])?;
                conv::items(c, &rows, false)?.remove(0)
            }
            Src::Snap(r, k) => Item::Thread(Thread {
                id: r.gm_thrid.to_string(),
                subject: r.subject,
                snippet: r.snippet,
                at: r.received_at,
                unread: false,
                n: k,
                container: conv::container_name("spam"),
                from: conv::who(&r.from_name, &r.from_addr, false, 0),
                att: false,
                needs: false,
                labels: Vec::new(),
                state: State::default(),
                stack: None,
                excerpt: None,
                projects: Vec::new(),
                dev: None,
                category: None,
                warn: None,
                invite: None,
                to: Vec::new(),
            }),
        });
    }
    Ok(ListPage {
        items,
        next,
        asof: "0".into(),
        total,
    })
}
