//! Inbox zero API (zero plan, section 5): `GET /sweep`, `POST /sweep/setup`,
//! `GET /suggestions`, `POST /suggestions/accept|dismiss`. Op `sweep` lives in `actions`.

use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};

use super::conv::{ApiError, ApiResult};
use crate::db::{now_unix, smart_rules, triage_log};
use crate::web::error::AppError;
use crate::web::{AppState, routes as web_routes};
use crate::zero::suggest::{self, AcceptIn, AcceptOut, DismissIn, DismissOut, Suggestions};
use crate::zero::sweep::{self, Sweep};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/sweep", get(get_sweep))
        .route("/suggestions", get(suggestions))
        .route("/suggestions/accept", post(accept))
        .route("/suggestions/dismiss", post(dismiss))
}

async fn get_sweep(State(s): State<AppState>) -> ApiResult<Json<Sweep>> {
    let me = web_routes::my_addrs(&s);
    let sw =
        s.db.call(move |c| sweep::batches(c, now_unix(), &me))
            .await?;
    Ok(Json(sw))
}

async fn suggestions(State(s): State<AppState>) -> ApiResult<Json<Suggestions>> {
    let me = web_routes::my_addrs(&s);
    let list =
        s.db.call(move |c| suggest::list(c, now_unix(), &me))
            .await?;
    Ok(Json(list))
}

/// Save the suggestion's smart rule; `apply` runs it on matching mail already here (same
/// core as `POST /smart-rules/{id}/apply`).
async fn accept(State(s): State<AppState>, Json(a): Json<AcceptIn>) -> ApiResult<Json<AcceptOut>> {
    let key = a.key.trim().to_string();
    let me = web_routes::my_addrs(&s);
    let k = key.clone();
    // The display name of the key, for the rule name.
    let name =
        s.db.call(move |c| {
            Ok(
                triage_log::collect(c, now_unix(), &me, Some(std::slice::from_ref(&k)), None)?
                    .into_iter()
                    .next()
                    .map(|(st, _)| st.name)
                    .unwrap_or_else(|| k.split_once(':').map_or(k.clone(), |(_, v)| v.into())),
            )
        })
        .await?;
    let input = suggest::rule_input(&key, &name, &a.action, a.days, a.to.as_deref())
        .map_err(|m| ApiError::bad("bad_suggestion", m))?;
    let rule =
        s.db.call(move |c| Ok(smart_rules::create(c, &input)))
            .await?
            .map_err(|e| match e {
                smart_rules::RuleError::Invalid(m) => ApiError::bad("bad_rule", m),
                smart_rules::RuleError::Db(e) => AppError::from(e).into(),
            })?;
    let mut applied = 0;
    if a.apply {
        let compiled = crate::workflow::smart::compile(rule.id, &rule.conditions, &rule.actions)
            .map_err(|m| ApiError::bad("bad_rule", m))?;
        let r = crate::web::workflow_routes::run_rule(&s, compiled, false).await?;
        applied = r.changed as i64;
    }
    Ok(Json(AcceptOut {
        rule_id: rule.id,
        applied,
    }))
}

async fn dismiss(
    State(s): State<AppState>,
    Json(d): Json<DismissIn>,
) -> ApiResult<Json<DismissOut>> {
    let key = d.key.trim().to_string();
    if !key.contains(':') {
        return Err(ApiError::bad("bad_key", "a key is `kind:value`"));
    }
    let until =
        s.db.call(move |c| triage_log::dismiss(c, &key, now_unix()))
            .await?;
    Ok(Json(DismissOut { until }))
}
