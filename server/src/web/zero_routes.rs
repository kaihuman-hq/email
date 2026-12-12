//! Inbox-zero game (docs/plans/v16-plan.md): `POST /zero/tick`, `GET /zero`, `POST /zero/pref`.
//! The browser reports its local day; the server counts open threads and keeps day rows.

use axum::extract::State;
use axum::routing::{get, post};
use axum::{Form, Json, Router};
use maud::{Markup, html};
use serde::{Deserialize, Serialize};

use super::AppState;
use super::error::{AppError, AppResult};
use super::templates::icon;
use crate::db::zero::{self, Cell};
use crate::db::{DbResult, now_unix};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/zero/tick", post(tick))
        .route("/zero", get(page))
        .route("/zero/pref", post(pref))
}

const WEEKS: i64 = 12;

#[derive(Deserialize)]
pub(crate) struct TickForm {
    day: String,
}

#[derive(Serialize, Default)]
pub(crate) struct Tick {
    on: bool,
    open: i64,
    zero: bool,
    first_today: bool,
    streak: i64,
    best: i64,
    peak: i64,
}

/// The browser's day must be within one day of the server's UTC day (time zones).
fn check_day(day: &str, now: i64) -> Result<(), AppError> {
    let n = zero::day_num(day).ok_or_else(|| AppError::bad("bad day"))?;
    if (n - zero::utc_day(now)).abs() > 1 {
        return Err(AppError::bad("day too far from server time"));
    }
    Ok(())
}

pub(crate) async fn tick(
    State(s): State<AppState>,
    Form(f): Form<TickForm>,
) -> AppResult<Json<Tick>> {
    let now = now_unix();
    check_day(&f.day, now)?;
    let out =
        s.db.call(move |c| -> DbResult<Tick> {
            // First sync still running: a half-empty inbox is not inbox zero.
            if !zero::enabled(c)? || !crate::db::today::sync_state(c)?.ready() {
                return Ok(Tick::default());
            }
            let open = zero::open_count(c)?;
            let r = zero::record(c, &f.day, open, now)?;
            let st = zero::streak(c, &f.day)?;
            Ok(Tick {
                on: true,
                open,
                zero: open == 0,
                first_today: r.first_today,
                streak: st.current,
                best: st.best,
                peak: r.day.peak,
            })
        })
        .await?;
    Ok(Json(out))
}

#[derive(Deserialize)]
struct PrefForm {
    on: String,
}

async fn pref(State(s): State<AppState>, Form(f): Form<PrefForm>) -> AppResult<Markup> {
    s.db.call(move |c| {
        let on = match f.on.as_str() {
            "toggle" => !zero::enabled(c)?,
            v => v != "0",
        };
        zero::set_enabled(c, on)
    })
    .await?;
    page_markup(&s, None).await
}

async fn page(State(s): State<AppState>) -> AppResult<Markup> {
    page_markup(&s, None).await
}

fn cell_name(c: Cell) -> &'static str {
    match c {
        Cell::Future => "future",
        Cell::None => "none",
        Cell::Visited => "visited",
        Cell::Zero => "zero",
    }
}

async fn page_markup(s: &AppState, today: Option<String>) -> AppResult<Markup> {
    let today = today.unwrap_or_else(|| zero::day_str(zero::utc_day(now_unix())));
    let t = today.clone();
    let (on, st, grid) =
        s.db.call(move |c| -> DbResult<_> {
            Ok((
                zero::enabled(c)?,
                zero::streak(c, &t)?,
                zero::grid(c, &t, WEEKS)?,
            ))
        })
        .await?;
    Ok(html! {
        section #zero.zero-page data-view="zero" {
            header.zero-head {
                h1 { "Inbox zero" }
                p.muted { "Days you opened the app and cleared Screener, Needs answer and everything flagged. Days you did not open it never count against you." }
            }
            @if on {
                div.zero-stats {
                    div.zero-streak {
                        span.zero-big { (st.current) }
                        span.muted { @if st.current == 1 { "day in a row" } @else { "days in a row" } }
                    }
                    div.zero-streak {
                        span.zero-big.soft { (st.best) }
                        span.muted { "best" }
                    }
                    @if st.zero_today { span.fact.fact-zero { (icon("check")) "Zero today" } }
                }
                div.zero-grid role="img" aria-label="Last 12 weeks" {
                    @for (day, cell) in &grid {
                        span.zero-cell data-cell=(cell_name(*cell)) title=(day) {}
                    }
                }
                p.zero-legend.muted {
                    span.zero-cell data-legend="none" {} " away "
                    span.zero-cell data-legend="visited" {} " visited "
                    span.zero-cell data-legend="zero" {} " zero"
                }
            } @else {
                p.muted { "The inbox-zero game is off: nothing is recorded or shown." }
            }
            form.zero-pref hx-post="/zero/pref" hx-target="#zero" hx-swap="outerHTML" {
                input type="hidden" name="on" value=(if on { "0" } else { "1" });
                button.btn.btn-ghost type="submit" { @if on { "Turn the game off" } @else { "Turn the game on" } }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn day_window() {
        let now = 86_400 * 100 + 5;
        let d = |n: i64| zero::day_str(n);
        assert!(check_day(&d(100), now).is_ok() && check_day(&d(99), now).is_ok());
        assert!(check_day(&d(101), now).is_ok());
        assert!(check_day(&d(102), now).is_err() && check_day("x", now).is_err());
    }
}
