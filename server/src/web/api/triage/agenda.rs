//! `GET /api/v1/agenda?tzo=&days=14` (`days` 1..31): the next days of the calendar as unix
//! times. Same source and window as the web agenda (`ai_routes::agenda_window`,
//! `calendar::store::events`); cancelled and declined events are left out as there.

use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use serde::Deserialize;

use crate::calendar::model::Event;
use crate::db::now_unix;
use crate::web::AppState;
use crate::web::ai_routes::{agenda_window, clamp_tzo};
use crate::web::api::conv::{ApiError, ApiResult};
use crate::web::api::model::{Agenda, AgendaEntry};

#[derive(Deserialize, Default)]
pub struct AgendaQuery {
    #[serde(default)]
    tzo: Option<String>,
    #[serde(default)]
    days: Option<String>,
}

/// `days`: 1..31, default 14.
fn days_of(raw: Option<&str>) -> Option<u32> {
    match raw.map(str::trim) {
        None | Some("") => Some(14),
        Some(d) => d.parse().ok().filter(|d| (1..=31).contains(d)),
    }
}

/// Unix time of local midnight of `YYYY-MM-DD` for a browser offset `tzo`.
fn local_midnight(date: &str, tzo: i64) -> Option<i64> {
    let y = date.get(0..4)?.parse().ok()?;
    let m = date.get(5..7)?.parse().ok()?;
    let d = date.get(8..10)?.parse().ok()?;
    Some(crate::calendar::days_from_civil(y, m, d) * 86_400 + tzo * 60)
}

/// `yes` / `maybe` / `no` of a Google response status.
fn answer_of(status: &str) -> Option<String> {
    match status {
        "accepted" => Some("yes"),
        "tentative" => Some("maybe"),
        "declined" => Some("no"),
        _ => None,
    }
    .map(str::to_string)
}

pub(crate) fn entries(events: &[Event], tzo: i64) -> Vec<AgendaEntry> {
    let mut out: Vec<AgendaEntry> = events
        .iter()
        .filter(|e| e.status != "cancelled" && e.my_status != "declined")
        .map(|e| {
            let (start, end) = if e.all_day {
                let s = e.start_date.as_deref().and_then(|d| local_midnight(d, tzo));
                let end = e.end_date.as_deref().and_then(|d| local_midnight(d, tzo));
                let start = s.unwrap_or(e.start_ts);
                (start, end.unwrap_or(start + 86_400))
            } else {
                (e.start_ts, e.end_ts.max(e.start_ts))
            };
            AgendaEntry {
                id: e.id.clone(),
                start,
                end,
                all_day: e.all_day,
                title: if e.summary.trim().is_empty() {
                    "(no title)".into()
                } else {
                    e.summary.clone()
                },
                r#where: Some(e.location.trim().to_string()).filter(|l| !l.is_empty()),
                answer: answer_of(&e.my_status),
            }
        })
        .collect();
    out.sort_by_key(|e| (e.start, !e.all_day));
    out
}

pub async fn agenda(
    State(s): State<AppState>,
    Query(q): Query<AgendaQuery>,
) -> ApiResult<Json<Agenda>> {
    let days = days_of(q.days.as_deref())
        .ok_or_else(|| ApiError::bad("bad_days", "days must be 1..31"))?;
    let tzo = clamp_tzo(q.tzo.as_deref());
    let (from, to) = agenda_window(now_unix(), tzo, days);
    let l = crate::calendar::store::events(&s, from, to, false)
        .await
        .map_err(|e| {
            tracing::warn!(error = ?e, "api agenda unavailable");
            ApiError(
                StatusCode::BAD_GATEWAY,
                "unavailable",
                "calendar unavailable".into(),
            )
        })?;
    Ok(Json(Agenda {
        connected: l.connected,
        items: entries(&l.events, tzo),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_midnight() {
        assert_eq!(days_of(None), Some(14));
        assert_eq!(days_of(Some("31")), Some(31));
        for bad in ["0", "32", "x", "-1"] {
            assert_eq!(days_of(Some(bad)), None, "{bad}");
        }
        // 2026-12-15 local midnight at UTC+1 (`tzo` = -60) is 23:00 UTC the day before.
        assert_eq!(
            local_midnight("2026-12-15", -60),
            Some(1_797_292_800 - 3600)
        );
        assert_eq!(answer_of("needsAction"), None);
        assert_eq!(answer_of("tentative").as_deref(), Some("maybe"));
    }
}
