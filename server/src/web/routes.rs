//! HTMX fragment endpoints (spec §8), SSE and static assets.

use std::convert::Infallible;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures::Stream;
use maud::Markup;
use serde::Deserialize;
use tokio::sync::broadcast::error::RecvError;

use super::error::{AppError, AppResult};
use super::{AppState, Assets, UiEvent, templates};
use crate::db::rules::{self, RuleAction};
use crate::db::{Container, threads};
use crate::imap::ImapCommand;

const PAGE: i64 = 100;

pub async fn healthz(State(state): State<AppState>) -> Response {
    match state
        .db
        .call(|c| Ok(c.query_row("SELECT 1", [], |_| Ok(()))?))
        .await
    {
        Ok(()) => (StatusCode::OK, "ok").into_response(),
        Err(e) => (StatusCode::SERVICE_UNAVAILABLE, e.to_string()).into_response(),
    }
}

/// `GET /`: embedded `index.html` (web build) or the maud fallback shell.
pub async fn index() -> Response {
    match Assets::get("index.html") {
        Some(f) => (
            [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
            f.data.into_owned(),
        )
            .into_response(),
        None => templates::shell().into_response(),
    }
}

/// Embedded asset, else the index (client-side fallback).
pub async fn static_asset(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    match Assets::get(path) {
        Some(file) => (
            [(header::CONTENT_TYPE, file.metadata.mimetype().to_string())],
            file.data.into_owned(),
        )
            .into_response(),
        None if path.contains('.') => StatusCode::NOT_FOUND.into_response(),
        None => index().await,
    }
}

fn parse_container(s: &str) -> AppResult<Container> {
    s.parse().map_err(AppError::bad)
}

pub async fn sidebar(State(s): State<AppState>) -> AppResult<Markup> {
    let counts = s.db.call(|c| threads::container_counts(c)).await?;
    Ok(templates::sidebar(&counts, None))
}

pub async fn container(State(s): State<AppState>, Path(name): Path<String>) -> AppResult<Markup> {
    let c = parse_container(&name)?;
    let rows =
        s.db.call(move |c0| threads::list_container(c0, c, PAGE, 0))
            .await?;
    Ok(templates::thread_list(c, &rows))
}

pub async fn thread(State(s): State<AppState>, Path(id): Path<i64>) -> AppResult<Markup> {
    let (t, msgs, read_uids) =
        s.db.call(move |c| {
            let t = threads::get_thread(c, id)?;
            let read_uids = if t.is_some() {
                threads::mark_thread_read(c, id)?
            } else {
                Vec::new()
            };
            let t = threads::get_thread(c, id)?;
            Ok((t, threads::thread_messages(c, id)?, read_uids))
        })
        .await?;
    let t = t.ok_or_else(|| AppError::not_found("thread not found"))?;
    if !read_uids.is_empty() {
        queue_imap(
            &s,
            ImapCommand::SetFlags {
                uids: read_uids,
                add: vec!["\\Seen".into()],
                remove: Vec::new(),
            },
            id,
        );
    }
    let from = super::compose::reply_identity(&s, &msgs);
    Ok(templates::thread_view(&t, &msgs, &from))
}

#[derive(Deserialize)]
pub struct SearchQuery {
    #[serde(default)]
    q: String,
    #[serde(default)]
    gmail: String,
}

pub async fn search(State(s): State<AppState>, Query(p): Query<SearchQuery>) -> AppResult<Markup> {
    if !p.gmail.is_empty() {
        return Ok(templates::search_results(&p.q, &[], true));
    }
    let q = p.q.clone();
    let hits = s.db.call(move |c| threads::search(c, &q, PAGE)).await?;
    Ok(templates::search_results(&p.q, &hits, false))
}

/// Queue a Gmail mutation without waiting: SQLite is the source of truth, so a
/// full or closed IMAP channel only logs (the change is not synced to Gmail).
fn queue_imap(s: &AppState, cmd: ImapCommand, gm_thrid: i64) {
    use tokio::sync::mpsc::error::TrySendError;
    match s.imap_tx.try_send(cmd) {
        Ok(()) => {}
        Err(TrySendError::Full(_)) => {
            tracing::warn!(
                gm_thrid,
                "imap command queue full; change not synced to Gmail"
            )
        }
        Err(TrySendError::Closed(_)) => {
            tracing::warn!(gm_thrid, "imap worker gone; change not synced to Gmail")
        }
    }
}

/// Move a thread, update SQLite, queue the Gmail label change and notify the UI.
pub async fn apply_container(
    s: &AppState,
    gm_thrid: i64,
    target: Container,
) -> AppResult<Container> {
    let (prev, uids) =
        s.db.call(move |c| {
            let prev = threads::set_container(c, gm_thrid, target)?;
            Ok((prev, threads::thread_uids(c, gm_thrid)?))
        })
        .await?;
    let prev = prev.ok_or_else(|| AppError::not_found("thread not found"))?;
    if prev != target {
        let (add, remove) = crate::imap::sync::thread_move_delta(Some(prev), target);
        let cmd = ImapCommand::SetContainer {
            gm_thrid,
            uids,
            add,
            remove,
        };
        queue_imap(s, cmd, gm_thrid);
    }
    let _ = s.ui_tx.send(UiEvent::ThreadUpdated { gm_thrid });
    Ok(prev)
}

fn hx_changed(body: Markup) -> Response {
    let mut r = body.into_response();
    r.headers_mut()
        .insert("hx-trigger", HeaderValue::from_static("mail-changed"));
    r
}

#[derive(Deserialize)]
pub struct MoveForm {
    container: String,
}

pub async fn move_thread(
    State(s): State<AppState>,
    Path(id): Path<i64>,
    Form(f): Form<MoveForm>,
) -> AppResult<Response> {
    let c = parse_container(&f.container)?;
    apply_container(&s, id, c).await?;
    Ok(hx_changed(templates::note(&format!(
        "Moved to {}",
        templates::label(c)
    ))))
}

#[derive(Deserialize)]
pub struct DecideForm {
    gm_thrid: i64,
    action: String,
    #[serde(default)]
    target: String,
    /// `domain` → rule on `@domain` instead of the exact address.
    #[serde(default)]
    scope: String,
}

pub async fn screener_decide(
    State(s): State<AppState>,
    Form(f): Form<DecideForm>,
) -> AppResult<Response> {
    let action: RuleAction = f.action.parse().map_err(AppError::bad)?;
    let target = if f.target.is_empty() {
        Container::NeedsAnswer
    } else {
        parse_container(&f.target)?
    };
    let (id, domain) = (f.gm_thrid, f.scope == "domain");
    let rule =
        s.db.call(move |c| {
            let Some(m) = threads::latest_message(c, id)? else {
                return Ok(None);
            };
            let pattern = if domain {
                rules::domain_pattern(&m.from_addr).unwrap_or(m.from_addr)
            } else {
                m.from_addr
            };
            Ok(Some(rules::upsert_rule(c, &pattern, action, target)?))
        })
        .await?
        .ok_or_else(|| AppError::not_found("thread not found"))?;
    apply_container(&s, id, rule.target_container).await?;
    Ok(hx_changed(templates::note("Rule saved")))
}

pub async fn promote(State(s): State<AppState>, Path(id): Path<i64>) -> AppResult<Response> {
    use crate::kaihuman::KaihumanError as K;
    match crate::kaihuman::promote(&s, id).await {
        Ok(r) => Ok(templates::kaihuman_badge(&r).into_response()),
        Err(K::Disabled) => Err(AppError(
            StatusCode::CONFLICT,
            "kaihuman is disabled".into(),
        )),
        Err(K::NotFound(_)) => Err(AppError::not_found("thread not found")),
        Err(K::Http(e)) => Err(AppError(StatusCode::BAD_GATEWAY, e)),
        Err(K::Db(e)) => Err(e.into()),
    }
}

pub async fn events(
    State(s): State<AppState>,
) -> (
    HeaderMap,
    Sse<impl Stream<Item = Result<Event, Infallible>>>,
) {
    let rx = s.ui_tx.subscribe();
    let stream = futures::stream::unfold(rx, |mut rx| async move {
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    let data = serde_json::to_string(&ev).unwrap_or_default();
                    return Some((Ok(Event::default().event(ev.name()).data(data)), rx));
                }
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => return None,
            }
        }
    });
    let mut h = HeaderMap::new();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    h.insert("x-accel-buffering", HeaderValue::from_static("no"));
    (h, Sse::new(stream).keep_alive(KeepAlive::default()))
}
