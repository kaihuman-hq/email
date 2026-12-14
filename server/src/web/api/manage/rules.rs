//! WP-S4 `rules` routes (`docs/plans/mobile2-plan.md`, section 3): smart rules CRUD, state,
//! preview / apply, and the rule-from-mail candidates.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};

use super::super::conv::{ApiError, ApiResult};
use super::model::{
    Rule, RuleBody, RuleCandidate, RuleFacts, RuleFromThread, RuleMatches, RulePreviewBody,
    RuleState, Rules,
};
use crate::db::rules as sender_rules;
use crate::db::smart_rules::{self, RuleError, RuleInput, SmartRule};
use crate::web::AppState;
use crate::web::workflow_routes::run_rule;
use crate::workflow::smart::{self, Action};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/rules", get(list).post(create))
        .route("/rules/preview", post(preview))
        .route("/rules/from-thread/{id}", get(from_thread))
        .route("/rules/{id}", axum::routing::put(update).delete(remove))
        .route("/rules/{id}/state", post(state))
        .route("/rules/{id}/apply", post(apply))
}

fn rule(r: SmartRule) -> Rule {
    Rule {
        id: r.id.to_string(),
        name: r.name,
        enabled: r.enabled,
        position: r.position,
        conditions: r.conditions,
        actions: r.actions,
    }
}

fn rule_error(e: RuleError) -> ApiError {
    match e {
        RuleError::Invalid(m) => ApiError::bad("bad_rule", m),
        RuleError::Db(e) => e.into(),
    }
}

fn input(b: RuleBody) -> RuleInput {
    RuleInput {
        name: b.name,
        enabled: b.enabled,
        conditions: b.conditions,
        actions: b.actions,
    }
}

fn no_rule() -> ApiError {
    ApiError::not_found("rule not found")
}

async fn list(State(s): State<AppState>) -> ApiResult<Json<Rules>> {
    let (smart, sender_total) =
        s.db.call(|c| Ok((smart_rules::list(c)?, sender_rules::list_rules(c)?.len())))
            .await?;
    Ok(Json(Rules {
        smart: smart.into_iter().map(rule).collect(),
        sender_total,
    }))
}

async fn create(
    State(s): State<AppState>,
    Json(b): Json<RuleBody>,
) -> ApiResult<(StatusCode, Json<Rule>)> {
    let input = input(b);
    let r =
        s.db.call(move |c| Ok(smart_rules::create(c, &input)))
            .await?
            .map_err(rule_error)?;
    Ok((StatusCode::CREATED, Json(rule(r))))
}

async fn update(
    State(s): State<AppState>,
    Path(id): Path<i64>,
    Json(b): Json<RuleBody>,
) -> ApiResult<Json<Rule>> {
    let input = input(b);
    let r =
        s.db.call(move |c| Ok(smart_rules::update(c, id, &input)))
            .await?
            .map_err(rule_error)?
            .ok_or_else(no_rule)?;
    Ok(Json(rule(r)))
}

async fn remove(State(s): State<AppState>, Path(id): Path<i64>) -> ApiResult<StatusCode> {
    if !s.db.call(move |c| smart_rules::delete(c, id)).await? {
        return Err(no_rule());
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn state(
    State(s): State<AppState>,
    Path(id): Path<i64>,
    Json(b): Json<RuleState>,
) -> ApiResult<Json<Rule>> {
    let r =
        s.db.call(move |c| {
            if let Some(on) = b.enabled
                && !smart_rules::set_enabled(c, id, on)?
            {
                return Ok(None);
            }
            if let Some(p) = b.position
                && !smart_rules::move_to(c, id, p)?
            {
                return Ok(None);
            }
            smart_rules::get(c, id)
        })
        .await?
        .ok_or_else(no_rule)?;
    Ok(Json(rule(r)))
}

fn matches(r: crate::web::workflow_routes::ApplyResult) -> RuleMatches {
    RuleMatches {
        n: r.matched,
        threads: r.threads.iter().take(50).map(i64::to_string).collect(),
    }
}

async fn preview(
    State(s): State<AppState>,
    Json(b): Json<RulePreviewBody>,
) -> ApiResult<Json<RuleMatches>> {
    // Matching does not depend on actions; any placeholder validates.
    let rule = smart::compile(0, &b.conditions, &[Action::MarkRead])
        .map_err(|m| ApiError::bad("bad_rule", m))?;
    Ok(Json(matches(run_rule(&s, rule, true).await?)))
}

async fn apply(State(s): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<RuleMatches>> {
    let r =
        s.db.call(move |c| smart_rules::get(c, id))
            .await?
            .ok_or_else(no_rule)?;
    let compiled = smart::compile(r.id, &r.conditions, &r.actions)
        .map_err(|m| ApiError::bad("bad_rule", m))?;
    Ok(Json(matches(run_rule(&s, compiled, false).await?)))
}

async fn from_thread(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<RuleFromThread>> {
    let cfg = std::sync::Arc::clone(&s.cfg);
    let f =
        s.db.call(move |c| smart_rules::mail_facts(c, &cfg, id))
            .await?
            .ok_or_else(|| ApiError::not_found("thread not found"))?;
    let name = match f.from_name.trim() {
        "" => f.from_addr.clone(),
        n => n.to_string(),
    };
    let candidates = smart::mail_candidates(&f)
        .into_iter()
        .map(|c| RuleCandidate {
            id: c.id,
            label: c.label,
            group: c.group,
            checked: c.checked,
            condition: c.condition,
        })
        .collect();
    Ok(Json(RuleFromThread {
        facts: RuleFacts {
            from_addr: f.from_addr,
            from_name: f.from_name,
            subject: f.subject,
            list_id: f.list_id,
            to_own: f.to_own,
            group_key: f.group_key,
            group_title: f.group_title,
        },
        candidates,
        name,
    }))
}
