//! Phase 3 routes: AI assistant fragments, `.ics` RSVP, agenda strip.
//! Every fragment renders empty when its feature is off, so the UI can
//! always request it.

use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use maud::{Markup, PreEscaped};
use serde::Deserialize;

use super::error::{AppError, AppResult};
use super::{AppState, ai_templates as t, compose};
use crate::calendar::model::Event;
use crate::calendar::{AgendaEvent, store};
use crate::db::{Container, now_unix, outbox, threads};
use crate::ics::{self, PartStat};
use crate::triage::ai::{self, AiError, KIND_EXTRACT, KIND_TRIAGE, TriageSuggestion};
use crate::workflow::rsvp_done;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/threads/{id}/ai", get(panel))
        .route("/threads/{id}/ai/triage", post(triage))
        .route("/threads/{id}/ai/extract", post(extract))
        .route("/threads/{id}/ai/draft", post(draft))
        .route("/threads/{id}/ai/reply", post(reply))
        .route("/threads/{id}/invites", get(invites))
        .route("/invites/{msgid}/rsvp", post(rsvp))
        .route("/threads/{id}/rsvp", post(thread_rsvp))
        .route("/agenda", get(agenda))
}

fn ai_err(e: AiError) -> AppError {
    match e {
        AiError::Disabled => AppError(StatusCode::CONFLICT, "AI is not configured".into()),
        AiError::NotFound(_) => AppError::not_found("thread not found"),
        AiError::Db(e) => e.into(),
        AiError::Budget => AppError(
            StatusCode::TOO_MANY_REQUESTS,
            "AI daily call budget used up".into(),
        ),
        AiError::Refused => AppError(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The model declined this thread".into(),
        ),
        e @ (AiError::Http(_) | AiError::Rejected(_) | AiError::BadOutput(_)) => {
            tracing::warn!(error = %e, "AI request failed");
            AppError(StatusCode::BAD_GATEWAY, "AI request failed".into())
        }
    }
}

/// `GET /threads/:id/ai`: cached suggestion/extraction + action buttons.
async fn panel(State(s): State<AppState>, Path(id): Path<i64>) -> AppResult<Markup> {
    if !ai::enabled(&s) {
        return Ok(t::empty());
    }
    let th =
        s.db.call(move |c| threads::get_thread(c, id))
            .await?
            .ok_or_else(|| AppError::not_found("thread not found"))?;
    let screener = th.container == Container::Screener.as_str();
    let sugg: Option<TriageSuggestion> = if screener {
        ai::cached_fresh(&s, id, KIND_TRIAGE)
            .await
            .map_err(ai_err)?
            .and_then(|v| serde_json::from_value(v).ok())
    } else {
        None
    };
    let ext = ai::cached_fresh(&s, id, KIND_EXTRACT)
        .await
        .map_err(ai_err)?;
    Ok(t::ai_panel(id, screener, sugg.as_ref(), ext.as_ref()))
}

/// `POST /threads/:id/ai/triage`: compute the screener suggestion now.
async fn triage(State(s): State<AppState>, Path(id): Path<i64>) -> AppResult<Markup> {
    let sugg = ai::triage_thread(&s, id).await.map_err(ai_err)?;
    let _ = s.ui_tx.send(super::UiEvent::ThreadUpdated { gm_thrid: id });
    Ok(t::triage_hint(id, &sugg))
}

/// `POST /threads/:id/ai/extract`: structured summary (cached; sent to kaihuman).
async fn extract(State(s): State<AppState>, Path(id): Path<i64>) -> AppResult<Markup> {
    let v = ai::extract_thread(&s, id).await.map_err(ai_err)?;
    Ok(t::extraction_view(&v))
}

#[derive(Deserialize)]
struct DraftQuery {
    #[serde(default)]
    fresh: Option<String>,
}

/// `POST /threads/:id/ai/draft[?fresh=1]`: reply draft as a `body` textarea.
async fn draft(
    State(s): State<AppState>,
    Path(id): Path<i64>,
    Query(q): Query<DraftQuery>,
) -> AppResult<Markup> {
    let fresh = q.fresh.is_some_and(|f| !f.is_empty() && f != "0");
    let text = ai::draft_reply(&s, id, fresh).await.map_err(ai_err)?;
    Ok(t::draft(id, &text))
}

/// `POST /threads/:id/ai/reply`: the normal reply composer, body prefilled
/// with the cached (or a new) draft.
async fn reply(State(s): State<AppState>, Path(id): Path<i64>) -> AppResult<Markup> {
    let text = ai::draft_reply(&s, id, false).await.map_err(ai_err)?;
    let uri: Uri = format!("/compose?thread={id}")
        .parse()
        .map_err(|_| AppError::bad("bad thread id"))?;
    let q = Query::try_from_uri(&uri).map_err(|e| AppError::bad(e.to_string()))?;
    let form = compose::compose_form(State(s), q).await?.into_string();
    Ok(PreEscaped(prefill_body(&form, &text)))
}

/// Put `text` (escaped) into the composer's empty `body` textarea.
fn prefill_body(form: &str, text: &str) -> String {
    const MARK: &str = "data-island=\"composer\"></textarea>";
    let escaped = maud::html! { (text) }.into_string();
    form.replacen(
        MARK,
        &format!("data-island=\"composer\">{escaped}</textarea>"),
        1,
    )
}

/// `GET /threads/:id/invites`: RSVP cards for `.ics` invites in the thread.
async fn invites(State(s): State<AppState>, Path(id): Path<i64>) -> AppResult<Markup> {
    let rows = s.db.call(move |c| ics::for_thread(c, id)).await?;
    let msgs = s.db.call(move |c| threads::thread_messages(c, id)).await?;
    let cards: Vec<_> = rows
        .into_iter()
        .filter_map(|(msgid, text, rsvp)| {
            let sender = msgs
                .iter()
                .find(|m| m.gm_msgid == msgid)
                .map(|m| m.from_addr.clone())
                .unwrap_or_default();
            ics::parse(&text).map(|inv| (msgid, inv, rsvp, sender))
        })
        .collect();
    Ok(t::invite_cards(&cards))
}

#[derive(Deserialize)]
struct RsvpForm {
    answer: String,
}

/// A reply queued in the outbox for one invite message.
struct Queued {
    id: String,
    thrid: i64,
    inv: ics::Invite,
    sender: String,
}

/// Queue a `METHOD:REPLY` to the organizer of the invite in `msgid` (undo window applies) and
/// record the answer on the message.
async fn queue_rsvp(s: &AppState, msgid: i64, answer: PartStat) -> AppResult<Queued> {
    let (thrid, text, _) =
        s.db.call(move |c| ics::get(c, msgid))
            .await?
            .ok_or_else(|| AppError::not_found("invite not found"))?;
    let inv = ics::parse(&text)
        .filter(|i| i.is_request())
        .ok_or_else(|| AppError::bad("this invite cannot be answered"))?;
    let msgs =
        s.db.call(move |c| threads::thread_messages(c, thrid))
            .await?;
    let parent = msgs.iter().find(|m| m.gm_msgid == msgid);
    let own = ics::own_attendee(&s.cfg, &inv);
    let ident = own
        .and_then(|a| s.cfg.identity(&a.email))
        .or_else(|| s.cfg.identity(&compose::reply_identity(s, &msgs)))
        .or_else(|| s.cfg.default_identity())
        .cloned()
        .ok_or_else(|| AppError::bad("no sending identity configured"))?;
    let attendee = own.map_or(ident.email.clone(), |a| a.email.clone());
    let email = ics::rsvp_email(
        &inv,
        &ident.email,
        &ident.name,
        &attendee,
        answer,
        parent,
        now_unix(),
    )
    .ok_or_else(|| AppError::bad("this invite cannot be answered"))?;
    let payload = serde_json::to_string(&email).map_err(|e| AppError::bad(e.to_string()))?;
    let send_at = now_unix() + outbox::UNDO_DELAY_SECS;
    let from = ident.email;
    let id =
        s.db.call(move |c| {
            let id = outbox::enqueue(c, &from, &payload, send_at)?;
            ics::set_rsvp(c, msgid, answer, &id)?;
            Ok(id)
        })
        .await?;
    let sender = parent.map(|m| m.from_addr.clone()).unwrap_or_default();
    Ok(Queued {
        id,
        thrid,
        inv,
        sender,
    })
}

/// A cancel of the RSVP mail (undo send) moves the thread back like the Undo of the move.
/// Best effort: the answer is already queued, so a failed record is logged, not an error.
async fn remember_move(s: &AppState, outbox_id: &str, thrid: i64, from: Option<Container>) {
    let Some(prev) = from else { return };
    let id = outbox_id.to_string();
    if let Err(e) =
        s.db.call(move |c| compose::record_after_send(c, &id, thrid, prev, Container::Done))
            .await
    {
        tracing::warn!(thrid, "rsvp: undo record failed: {e:?}");
    }
}

/// `POST /invites/:gm_msgid/rsvp` (`answer` = accepted|tentative|declined):
/// queue a `METHOD:REPLY` to the organizer through the outbox (undo applies).
async fn rsvp(
    State(s): State<AppState>,
    Path(msgid): Path<i64>,
    Form(f): Form<RsvpForm>,
) -> AppResult<Response> {
    let answer = PartStat::parse(&f.answer).ok_or_else(|| AppError::bad("unknown answer"))?;
    let q = queue_rsvp(&s, msgid, answer).await?;
    let moved = rsvp_done::after_answer(&s, q.thrid).await;
    remember_move(&s, &q.id, q.thrid, moved).await;
    let card = t::rsvp_sent(
        msgid,
        &q.inv,
        answer.as_str(),
        &q.sender,
        &q.id,
        outbox::UNDO_DELAY_SECS,
    );
    Ok(t::rsvp_sent_response(
        card,
        answer.as_str(),
        moved.map(|from| (q.thrid, from)),
    ))
}

/// How a list-row answer travels.
#[derive(Debug, PartialEq, Eq)]
pub enum RsvpPath {
    /// Patch / delete this cached Google event.
    Calendar(String),
    Outbox,
}

/// Google Calendar when the connected account has an event with the invite's UID, else a
/// reply mail through the outbox.
pub fn pick_rsvp_path(connected: bool, cal_event_id: Option<String>) -> RsvpPath {
    match cal_event_id {
        Some(id) if connected => RsvpPath::Calendar(id),
        _ => RsvpPath::Outbox,
    }
}

fn answer_label(a: PartStat) -> &'static str {
    match a {
        PartStat::Accepted => "Going",
        PartStat::Tentative => "Maybe",
        PartStat::Declined => "Not going",
    }
}

/// `POST /threads/:thrid/rsvp` (`answer` = accepted|tentative|declined|remove): answer the
/// invite in the thread's newest message from a list row. JSON `{ok, via, answer, label,
/// outbox_id?, moved}` (`moved` = `{from, to: "done"}` or null: an answer moves the thread to
/// Done, `workflow::rsvp_done`); `remove` (a cancelled event) needs the event in the connected calendar.
async fn thread_rsvp(
    State(s): State<AppState>,
    Path(thrid): Path<i64>,
    Form(f): Form<RsvpForm>,
) -> Response {
    match thread_rsvp_inner(&s, thrid, &f.answer).await {
        Ok(v) => axum::Json(v).into_response(),
        Err(r) => r,
    }
}

#[allow(clippy::result_large_err)]
async fn thread_rsvp_inner(
    s: &AppState,
    thrid: i64,
    answer: &str,
) -> Result<serde_json::Value, Response> {
    use crate::calendar::recur::Scope;
    if !answer.trim().eq_ignore_ascii_case("remove") {
        let a = PartStat::parse(answer)
            .ok_or_else(|| AppError::bad("unknown answer").into_response())?;
        let o = thread_rsvp_core(s, thrid, a)
            .await
            .map_err(IntoResponse::into_response)?;
        let mut v = serde_json::json!({"ok": true, "via": o.via.as_str(), "answer": a.as_str(),
            "label": answer_label(a), "moved": o.moved});
        if let Some(id) = o.outbox_id {
            v["outbox_id"] = id.into();
        }
        return Ok(v);
    }
    let (_, connected, ev) = newest_invite(s, thrid)
        .await
        .map_err(IntoResponse::into_response)?;
    let RsvpPath::Calendar(id) = pick_rsvp_path(connected, ev) else {
        return Err(AppError::bad("event is not in your calendar").into_response());
    };
    store::delete(s, &id, None, Scope::This, false)
        .await
        .map_err(IntoResponse::into_response)?;
    Ok(
        serde_json::json!({"ok": true, "via": "calendar", "answer": "remove", "label": "Removed", "moved": null}),
    )
}

/// (gm_msgid, calendar connected, cached event id) of the invite in the thread's newest message.
async fn newest_invite(s: &AppState, thrid: i64) -> AppResult<(i64, bool, Option<String>)> {
    s.db.call(move |c| {
        let Some((_, msgid, text, _)) = ics::newest_for_threads(c, &[thrid])?.into_iter().next()
        else {
            return Ok(None);
        };
        let uid = ics::parse(&text).map(|i| i.uid).unwrap_or_default();
        let connected = crate::db::calendar::account_get(c)?.is_some();
        let ev = crate::db::calendar::ids_by_uid(c, std::slice::from_ref(&uid))?.remove(&uid);
        Ok(Some((msgid, connected, ev)))
    })
    .await?
    .ok_or_else(|| AppError::not_found("no invite in this thread"))
}

/// How an answer went out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RsvpVia {
    Calendar,
    Outbox,
}

impl RsvpVia {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Calendar => "calendar",
            Self::Outbox => "outbox",
        }
    }
}

/// Result of [`thread_rsvp_core`].
#[derive(Debug, Clone)]
pub(crate) struct RsvpSent {
    pub via: RsvpVia,
    pub outbox_id: Option<String>,
    pub moved: Option<crate::web::api::model::Moved>,
}

/// Answer the invite in the thread's newest message (web rows and `/api/v1`): Google Calendar
/// when the event is cached for a connected account (falls back to mail on failure), else a
/// reply mail through the outbox; then the thread moves to Done (`workflow::rsvp_done`).
pub(crate) async fn thread_rsvp_core(
    s: &AppState,
    thrid: i64,
    answer: PartStat,
) -> AppResult<RsvpSent> {
    use crate::calendar::recur::Scope;
    let (msgid, connected, ev) = newest_invite(s, thrid).await?;
    if let RsvpPath::Calendar(id) = pick_rsvp_path(connected, ev) {
        match store::rsvp(s, &id, answer.as_str(), Scope::This).await {
            Ok(_) => {
                s.db.call(move |c| ics::set_rsvp_local(c, msgid, answer))
                    .await?;
                let moved = rsvp_done::moved(rsvp_done::after_answer(s, thrid).await);
                return Ok(RsvpSent {
                    via: RsvpVia::Calendar,
                    outbox_id: None,
                    moved,
                });
            }
            Err(e) => tracing::warn!("calendar rsvp failed, answering by mail instead: {e:?}"),
        }
    }
    let q = queue_rsvp(s, msgid, answer).await?;
    let from = rsvp_done::after_answer(s, thrid).await;
    remember_move(s, &q.id, thrid, from).await;
    let moved = rsvp_done::moved(from);
    Ok(RsvpSent {
        via: RsvpVia::Outbox,
        outbox_id: Some(q.id),
        moved,
    })
}

#[derive(Deserialize)]
struct AgendaQuery {
    /// `Date.getTimezoneOffset()` of the browser: local = UTC - tzo minutes.
    #[serde(default)]
    tzo: Option<String>,
}

/// Offset in minutes, clamped to the real range; missing or garbage means UTC.
pub(crate) fn clamp_tzo(raw: Option<&str>) -> i64 {
    raw.and_then(|v| v.trim().parse::<i64>().ok())
        .unwrap_or(0)
        .clamp(-840, 840)
}

/// Local `YYYY-MM-DD` of `ts` for a browser offset `tzo` (minutes).
fn local_day(ts: i64, tzo: i64) -> String {
    crate::calendar::rfc3339_utc(ts - tzo * 60)[..10].to_string()
}

/// Cached events as agenda rows: local day and times, all-day first, ongoing ones under today.
fn cache_agenda(events: &[Event], tzo: i64, today: &str) -> Vec<AgendaEvent> {
    let hhmm = |ts: i64| crate::calendar::rfc3339_utc(ts - tzo * 60)[11..16].to_string();
    let mut out: Vec<AgendaEvent> = events
        .iter()
        .filter(|e| e.status != "cancelled" && e.my_status != "declined")
        .filter_map(|e| {
            let (day, start, end) = if e.all_day {
                let d = e.start_date.clone()?;
                if e.end_date.as_deref().is_some_and(|x| x <= today) {
                    return None;
                }
                (d, None, None)
            } else {
                (
                    local_day(e.start_ts, tzo),
                    Some(hhmm(e.start_ts)),
                    (e.end_ts > e.start_ts).then(|| hhmm(e.end_ts)),
                )
            };
            Some(AgendaEvent {
                id: e.id.clone(),
                summary: if e.summary.trim().is_empty() {
                    "(no title)".into()
                } else {
                    e.summary.clone()
                },
                day: day.max(today.to_string()),
                start,
                end,
                location: e.location.clone(),
                html_link: e.html_link.clone(),
            })
        })
        .collect();
    out.sort_by(|a, b| (&a.day, &a.start).cmp(&(&b.day, &b.start)));
    out
}

/// Local midnight today .. `days` later, for a browser offset `tzo` (minutes).
pub(crate) fn agenda_window(now: i64, tzo: i64, days: u32) -> (i64, i64) {
    let local_midnight = (now - tzo * 60).div_euclid(86_400) * 86_400 + tzo * 60;
    (local_midnight, local_midnight + i64::from(days) * 86_400)
}

/// `GET /agenda[?tzo=<minutes>]`: next-days strip; empty when the calendar is not configured.
/// A connected account is read through the event cache; else the feed / legacy token read.
async fn agenda(State(s): State<AppState>, Query(q): Query<AgendaQuery>) -> Markup {
    let cfg = &s.cfg.calendar;
    let tzo = clamp_tzo(q.tzo.as_deref());
    let now = now_unix();
    let today = local_day(now, tzo);
    let days = cfg.days.clamp(1, 31);
    let (src, _) = store::load_source(&s).await;
    if cfg.enabled && matches!(src, crate::calendar::Source::Connected { .. }) {
        let (local_midnight, to) = agenda_window(now, tzo, days);
        return match store::events(&s, local_midnight, to, false).await {
            Ok(l) => t::agenda(&cache_agenda(&l.events, tzo, &today), days, &today),
            Err(e) => {
                tracing::warn!(error = ?e, "agenda unavailable");
                t::agenda_error()
            }
        };
    }
    if !crate::calendar::is_configured(cfg) {
        return t::empty();
    }
    match crate::calendar::agenda(cfg).await {
        Ok(ev) => t::agenda(&ev, days, &today),
        Err(e) => {
            tracing::warn!(error = %e, "agenda unavailable");
            t::agenda_error()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefill_escapes_into_composer() {
        let form = r#"<form><textarea name="body" data-island="composer"></textarea></form>"#;
        let out = prefill_body(form, "Hi <b>&</b>");
        assert!(out.contains(r#"data-island="composer">Hi &lt;b&gt;&amp;&lt;/b&gt;</textarea>"#));
    }
}
