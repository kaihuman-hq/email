//! WP-S4 `activity` route (`docs/plans/mobile2-plan.md`, section 3): the Home view as JSON.

use axum::extract::{Query, State};
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;

use super::model::{
    ActivityOut, Busiest, Heat, Others, Report, Reports, RuleActivity, RuleRun, Top,
};
use crate::calendar::rfc3339_utc;
use crate::db::home::{self, Range};
use crate::db::now_unix;
use crate::web::AppState;
use crate::web::api::conv::{ApiError, ApiResult};
use crate::web::home::{WEEKS, compare, first_day, levels, load, others, parse_tzo};
use crate::web::routes::my_addrs;

pub fn routes() -> Router<AppState> {
    Router::new().route("/activity", get(activity))
}

#[derive(Deserialize)]
struct Q {
    tzo: Option<String>,
    range: Option<String>,
}

fn report(r: &home::Report, daily_week: Option<i64>) -> Report {
    let counts: Vec<i64> = r.top.iter().map(|t| t.n).collect();
    Report {
        received: r.received,
        sent: r.sent,
        rules: r.rules,
        archived: r.archived,
        deleted: r.deleted,
        spam: r.spam,
        senders: r.senders,
        busiest: r.busiest.map(|(hour, n)| Busiest { hour, n }),
        top: r
            .top
            .iter()
            .map(|t| Top {
                addr: t.addr.clone(),
                name: t.name.clone(),
                n: t.n,
            })
            .collect(),
        others: others(&counts, r.received, r.senders).map(|_| Others {
            n: r.received - counts.iter().take(5).sum::<i64>(),
            senders: r.senders - counts.len().min(5) as i64,
        }),
        compare: daily_week.and_then(|w| compare(r.received, w)),
    }
}

async fn activity(State(s): State<AppState>, Query(q): Query<Q>) -> ApiResult<Json<ActivityOut>> {
    let range = match q.range.as_deref() {
        None | Some("7d") => Range::Week,
        Some("24h") => Range::Day,
        Some("4w") => Range::Month,
        Some(_) => return Err(ApiError::bad("bad_range", "range is 24h, 7d or 4w")),
    };
    let tzo = parse_tzo(q.tzo.as_deref());
    let now = now_unix();
    let me = my_addrs(&s);
    let d = s.db.call(move |c| load(c, &me, now, tzo)).await?;
    let first = first_day(d.today);
    let mut days = d.heat.clone();
    days.resize((WEEKS * 7) as usize, 0);
    let lv = levels(&days);
    let arrivals = d
        .arrivals
        .iter()
        .find(|(r, _)| *r == range)
        .map(|(_, v)| v.clone())
        .unwrap_or_default();
    Ok(Json(ActivityOut {
        heat: Heat {
            first_day: rfc3339_utc(first * 86_400)[..10].to_string(),
            days,
            levels: lv,
        },
        report: Reports {
            yesterday: report(&d.yesterday, Some(d.week.received)),
            week: report(&d.week, None),
        },
        arrivals,
        rules: d
            .rules
            .iter()
            .map(|g| RuleActivity {
                rule_id: g.rule_id.to_string(),
                name: g.name.clone(),
                total: g.total,
                last_at: g.last_at,
                actions: g.actions.clone(),
                runs: g
                    .runs
                    .iter()
                    .map(|r| RuleRun {
                        at: r.at,
                        thread: r.gm_thrid.to_string(),
                        from: r.from_addr.clone(),
                        subject: r.subject.clone(),
                        actions: r.actions.clone(),
                    })
                    .collect(),
            })
            .collect(),
    }))
}
