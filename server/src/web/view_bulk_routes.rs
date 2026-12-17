//! Whole-folder bulk (docs/workflow-api.md, "Whole-folder bulk"): `GET /view/{view}/bulk`
//! counts the threads of a container under the current quick filters, `POST` marks them
//! all done or deletes them, beyond the rows the list loaded. Same Gmail mirroring as the
//! per-thread actions (`apply_bulk` / trash schedule).

use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::Response;
use axum::routing::get;
use axum::{Form, Router};
use serde::{Deserialize, Serialize};

use super::error::{AppError, AppResult};
use super::routes::{FilterQuery, list_filter, my_addrs};
use super::workflow_routes::{apply_bulk, changed, reply};
use super::{AppState, UiEvent, templates};
use crate::db::{Container, threads};
use crate::workflow::smart::Effects;

pub fn router() -> Router<AppState> {
    Router::new().route("/view/{view}/bulk", get(count).post(run))
}

#[derive(Deserialize)]
pub struct BulkForm {
    action: String,
    #[serde(default)]
    f: String,
}

#[derive(Serialize)]
struct Count {
    view: Container,
    count: i64,
}

#[derive(Serialize)]
struct Prev {
    gm_thrid: i64,
    previous: Container,
}

#[derive(Serialize)]
struct Done {
    view: Container,
    action: &'static str,
    threads: usize,
    /// `done`: where each thread was (undo = `POST /threads/{id}/container`).
    moved: Vec<Prev>,
    /// `trash`: ids hidden (undo = `POST /threads/{id}/untrash`).
    ids: Vec<i64>,
}

fn view(name: &str) -> AppResult<Container> {
    match name.parse::<Container>().map_err(AppError::bad)? {
        Container::Screener => Err(AppError::bad("The Screener has its own decisions")),
        c => Ok(c),
    }
}

async fn ids_of(s: &AppState, c: Container, f: String) -> AppResult<Vec<i64>> {
    let me = my_addrs(s);
    Ok(s.db
        .call(move |x| {
            let lf = list_filter(x, &f, &me)?;
            Ok(threads::list_container_filtered(x, c, &lf, i64::MAX, 0)?
                .into_iter()
                .map(|t| t.gm_thrid)
                .collect())
        })
        .await?)
}

/// `GET /view/{view}/bulk?f=`: how many threads "all" would touch.
pub async fn count(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(name): Path<String>,
    Query(fq): Query<FilterQuery>,
) -> AppResult<Response> {
    let c = view(&name)?;
    let n = ids_of(&s, c, fq.f).await?.len() as i64;
    Ok(reply(&h, &Count { view: c, count: n }, |o| {
        templates::note(&format!("{} conversations", o.count))
    }))
}

/// `POST /view/{view}/bulk` (`action=done|trash`, `f` filters): every thread of the container.
pub async fn run(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(name): Path<String>,
    Form(f): Form<BulkForm>,
) -> AppResult<Response> {
    let c = view(&name)?;
    let action = match f.action.as_str() {
        "done" => "done",
        "trash" => "trash",
        a => return Err(AppError::bad(format!("bad action `{a}`"))),
    };
    let ids = ids_of(&s, c, f.f).await?;
    let mut out = Done {
        view: c,
        action,
        threads: 0,
        moved: Vec::new(),
        ids: Vec::new(),
    };
    if action == "done" {
        if c != Container::Done {
            let r = apply_bulk(
                &s,
                ids.clone(),
                Effects {
                    container: Some(Container::Done),
                    ..Default::default()
                },
            )
            .await?;
            out.threads = r.threads;
            out.moved = r
                .changed
                .into_iter()
                .map(|gm_thrid| Prev {
                    gm_thrid,
                    previous: c,
                })
                .collect();
        }
    } else {
        let me = super::routes::my_addrs(&s);
        let done =
            s.db.call(move |x| {
                let mut done = Vec::new();
                for id in ids {
                    if crate::db::triage_log::trash(x, id, "bulk", &me)? {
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
        out.threads = done.len();
        out.ids = done;
    }
    let ids = if out.ids.is_empty() {
        out.moved.iter().map(|p| p.gm_thrid).collect()
    } else {
        out.ids.clone()
    };
    let mut r = changed(&h, &out, |o| {
        templates::note(&format!("{} conversations {}", o.threads, o.action))
    });
    // Zero plan F2: a bulk act that crossed a learning bar also carries the rule suggestion.
    let t = super::suggest_routes::trigger_many(&s, ids).await;
    r.headers_mut().insert("hx-trigger", t);
    Ok(r)
}
