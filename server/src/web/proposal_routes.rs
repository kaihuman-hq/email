//! Delete proposals (v16 WP-B): `GET /view/proposed`, `POST /proposals/trash|keep|forget`.
//! The server always recomputes: only threads that are proposals right now are deleted,
//! through the ordinary trash path (undo window, then Gmail's Trash).

use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Form, Router};
use maud::Markup;
use serde::{Deserialize, Serialize};

use super::error::{AppError, AppResult};
use super::proposal_templates as tpl;
use super::routes::{fill_sender_counts, my_addrs, row_meta};
use super::templates::{self, RowMeta};
use super::workflow_routes::{changed, reply};
use super::{AppState, UiEvent};
use crate::db::threads::ThreadRow;
use crate::db::{DbResult, delete_log, now_unix};
use crate::proposals::{CONTAINERS, Proposal};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/view/proposed", get(view))
        .route("/proposals/trash", post(trash_proposed))
        .route("/proposals/keep", post(keep))
        .route("/proposals/forget", post(forget))
}

type Rows = Vec<(ThreadRow, RowMeta)>;

fn mark(m: &mut RowMeta, p: &Proposal) {
    m.proposed = Some((p.evidence(), p.key.clone()));
}

/// Split a container page: rows that are proposals leave the list (marked) for the
/// "To be deleted" section. Only for the containers that can hold proposals.
pub(crate) fn split(
    c: &rusqlite::Connection,
    me: &[String],
    container: &str,
    rows: Rows,
) -> DbResult<(Rows, Rows)> {
    if !CONTAINERS.contains(&container) {
        return Ok((rows, Vec::new()));
    }
    let ids: Vec<i64> = rows.iter().map(|(t, _)| t.gm_thrid).collect();
    let props = delete_log::propose(c, me, &ids, now_unix())?;
    if props.is_empty() {
        return Ok((rows, Vec::new()));
    }
    let (mut keep, mut out) = (Vec::new(), Vec::new());
    for (t, mut m) in rows {
        match props.get(&t.gm_thrid) {
            Some(p) => {
                mark(&mut m, p);
                out.push((t, m));
            }
            None => keep.push((t, m)),
        }
    }
    Ok((keep, out))
}

/// The section markup for a container page (`None` when nothing is proposed).
pub(crate) fn section(container: &str, rows: &[(ThreadRow, RowMeta)]) -> Option<Markup> {
    (!rows.is_empty()).then(|| tpl::section(container, rows, now_unix()))
}

fn scope(view: &str) -> AppResult<Vec<&'static str>> {
    if view == "all" {
        return Ok(CONTAINERS.to_vec());
    }
    CONTAINERS
        .iter()
        .find(|c| **c == view)
        .map(|c| vec![*c])
        .ok_or_else(|| AppError::bad(format!("no proposals in `{view}`")))
}

/// `GET /view/proposed`: every proposal (Needs answer, Waiting, Feed, Records) and the
/// learned keys.
async fn view(State(s): State<AppState>) -> AppResult<Markup> {
    let me = my_addrs(&s);
    let (rows, learned) =
        s.db.call(move |c| {
            let now = now_unix();
            let props = delete_log::propose_in(c, &me, CONTAINERS, now)?;
            let mut rows = Vec::with_capacity(props.len());
            for p in &props {
                let Some(t) = crate::db::threads::get_thread(c, p.gm_thrid)? else {
                    continue;
                };
                let mut m = row_meta(c, &me, p.gm_thrid)?;
                mark(&mut m, p);
                rows.push((t, m));
            }
            fill_sender_counts(c, &me, &mut rows)?;
            Ok((rows, delete_log::learned(c)?))
        })
        .await?;
    Ok(tpl::page(&rows, &learned, now_unix()))
}

#[derive(Deserialize)]
struct TrashForm {
    view: String,
    /// Comma-separated thread ids the user saw.
    #[serde(default)]
    ids: String,
}

#[derive(Serialize)]
struct Trashed {
    trashed: Vec<i64>,
}

fn parse_ids(s: &str) -> Vec<i64> {
    s.split(',').filter_map(|x| x.trim().parse().ok()).collect()
}

/// `POST /proposals/trash`: delete the given ids that are still proposals in `view`.
async fn trash_proposed(
    State(s): State<AppState>,
    h: HeaderMap,
    Form(f): Form<TrashForm>,
) -> AppResult<Response> {
    let containers = scope(&f.view)?;
    let asked = parse_ids(&f.ids);
    let me = my_addrs(&s);
    let done =
        s.db.call(move |c| {
            let now = now_unix();
            let mut ids = Vec::new();
            for id in asked {
                let ok = crate::db::threads::get_thread(c, id)?
                    .is_some_and(|t| containers.contains(&t.container.as_str()));
                if ok {
                    ids.push(id);
                }
            }
            let props = delete_log::propose(c, &me, &ids, now)?;
            let mut done = Vec::new();
            for id in ids.into_iter().filter(|id| props.contains_key(id)) {
                if crate::db::triage_log::trash(c, id, "key", &me)? {
                    delete_log::mark_via_proposal(c, id, now_unix())?;
                    done.push(id);
                }
            }
            Ok(done)
        })
        .await?;
    for &id in &done {
        crate::trash::schedule(&s, id);
        let _ = s.ui_tx.send(UiEvent::ThreadUpdated { gm_thrid: id });
    }
    Ok(changed(&h, &Trashed { trashed: done }, |o| {
        templates::note(&format!("{} conversations deleted", o.trashed.len()))
    }))
}

#[derive(Deserialize)]
struct KeepForm {
    thrid: String,
}

#[derive(Serialize)]
struct Kept {
    kept: Vec<i64>,
    keys: Vec<String>,
}

/// `POST /proposals/keep`: `thrid` (one id or a comma list). The thread is never proposed
/// again; its proposing key pauses 30 days, for good on the second Keep.
async fn keep(
    State(s): State<AppState>,
    h: HeaderMap,
    Form(f): Form<KeepForm>,
) -> AppResult<Response> {
    let ids = parse_ids(&f.thrid);
    if ids.is_empty() {
        return Err(AppError::bad("thrid missing"));
    }
    let me = my_addrs(&s);
    let out =
        s.db.call(move |c| {
            let now = now_unix();
            let props = delete_log::propose(c, &me, &ids, now)?;
            let mut out = Kept {
                kept: Vec::new(),
                keys: Vec::new(),
            };
            for id in ids {
                if crate::db::threads::get_thread(c, id)?.is_none() {
                    continue;
                }
                let key = props.get(&id).map(|p| p.key.clone());
                delete_log::keep(c, id, key.as_deref(), now)?;
                out.kept.push(id);
                if let Some(k) = key
                    && !out.keys.contains(&k)
                {
                    out.keys.push(k);
                }
            }
            Ok(out)
        })
        .await?;
    Ok(changed(&h, &out, |o| {
        templates::note(&format!("Kept {}", o.kept.len()))
    }))
}

#[derive(Deserialize)]
struct ForgetForm {
    key: String,
}

#[derive(Serialize)]
struct Forgot {
    key: String,
    removed: usize,
}

/// `POST /proposals/forget`: drop a key's verdict and delete history.
async fn forget(
    State(s): State<AppState>,
    h: HeaderMap,
    Form(f): Form<ForgetForm>,
) -> AppResult<Response> {
    let key = f.key.trim().to_string();
    if crate::proposals::key_kind(&key).is_none() {
        return Err(AppError::bad("bad key"));
    }
    let k = key.clone();
    let removed = s.db.call(move |c| delete_log::forget(c, &k)).await?;
    Ok(reply(&h, &Forgot { key, removed }, |o| {
        templates::note(&format!("Forgot {}", o.key))
    }))
}
