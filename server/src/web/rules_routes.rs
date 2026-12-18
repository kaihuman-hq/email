//! Sender rules view (docs/workflow-api.md, "Sender rules"): `GET /rules` with search, domain,
//! decision and grouping params, `DELETE /rules/{pattern}` and `POST /rules/bulk`.

use axum::Form;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use serde::Deserialize;

use super::error::{AppError, AppResult};
use super::routes::apply_container_via;
use super::{AppState, rules_templates as tpl};
use crate::db::rules::{self, RuleAction, RuleFilter};
use crate::db::{Container, threads};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/rules", get(rules_view))
        .route("/rules/bulk", post(bulk))
        .route("/rules/{pattern}", delete(delete_rule))
}

/// Query of `GET /rules`; also the hidden fields of the bulk form.
#[derive(Debug, Default, Deserialize)]
pub struct ViewQuery {
    #[serde(default)]
    pub q: String,
    #[serde(default)]
    pub domain: String,
    #[serde(default)]
    pub decision: String,
    /// `domain` groups the list by domain.
    #[serde(default)]
    pub group: String,
}

impl ViewQuery {
    fn filter(&self) -> AppResult<RuleFilter> {
        let decision = match self.decision.trim() {
            "" => None,
            d => Some(d.parse::<RuleAction>().map_err(AppError::bad)?),
        };
        Ok(RuleFilter {
            q: self.q.clone(),
            domain: self.domain.clone(),
            decision,
        })
    }
}

async fn render(
    s: &AppState,
    q: ViewQuery,
    body_only: bool,
) -> AppResult<axum::response::Html<String>> {
    let f = q.filter()?;
    let (shown, all) =
        s.db.call(move |c| Ok((rules::filter_rules(c, &f)?, rules::list_rules(c)?)))
            .await?;
    let m = if body_only {
        tpl::rules_body(&q, shown, all.len())
    } else {
        tpl::rules_page(&q, shown, &all)
    };
    Ok(axum::response::Html(m.into_string()))
}

/// `GET /rules?q=&domain=&decision=allow|block&group=domain`. With `HX-Target: rules-body`
/// only the list part is returned (search box, filters stay put).
pub async fn rules_view(
    State(s): State<AppState>,
    h: HeaderMap,
    Query(q): Query<ViewQuery>,
) -> AppResult<Response> {
    let body_only = h.get("hx-target").is_some_and(|v| v == "rules-body");
    Ok(render(&s, q, body_only).await?.into_response())
}

fn changed(r: impl IntoResponse) -> Response {
    let mut r = r.into_response();
    r.headers_mut()
        .insert("hx-trigger", HeaderValue::from_static("mail-changed"));
    r
}

/// `DELETE /rules/{pattern}`: remove one rule; returns the refreshed page.
pub async fn delete_rule(
    State(s): State<AppState>,
    Path(pattern): Path<String>,
) -> AppResult<Response> {
    if !s.db.call(move |c| rules::delete_rule(c, &pattern)).await? {
        return Err(AppError::not_found("rule not found"));
    }
    Ok(changed(render(&s, ViewQuery::default(), false).await?))
}

/// `POST /rules/bulk`: repeated `pattern`, `action` = `set` | `delete`; for `set` a
/// `decision` (`allow` | `block`) and an optional `target` container for allow. The view
/// fields `q`, `domain`, `filter` (decision filter) and `group` are echoed back so the page
/// keeps its filters. Setting a decision re-routes the screener threads the new rules cover,
/// like `POST /screener/decide`. Unknown patterns are skipped. Returns the refreshed page.
pub async fn bulk(
    State(s): State<AppState>,
    Form(fields): Form<Vec<(String, String)>>,
) -> AppResult<Response> {
    let field = |k: &str| {
        fields
            .iter()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.trim())
            .unwrap_or("")
    };
    let mut patterns: Vec<String> = fields
        .iter()
        .filter(|(n, _)| n == "pattern")
        .map(|(_, v)| rules::normalize_pattern(v))
        .collect();
    patterns.sort_unstable();
    patterns.dedup();
    if patterns.is_empty() {
        return Err(AppError::bad("no rule selected"));
    }
    match field("action") {
        "delete" => {
            s.db.call(move |c| rules::bulk_delete(c, &patterns)).await?;
        }
        "set" => {
            let decision: RuleAction = field("decision").parse().map_err(AppError::bad)?;
            let target: Option<Container> = match field("target") {
                "" => None,
                t => Some(t.parse().map_err(AppError::bad)?),
            };
            let saved =
                s.db.call(move |c| rules::bulk_set(c, &patterns, decision, target))
                    .await?;
            let moves =
                s.db.call(move |c| {
                    let mut moves = Vec::new();
                    for row in threads::list_screener(c, i64::MAX)? {
                        // Same precedence as triage: exact address before domain.
                        if let Some(r) = rules::match_sender(c, &row.from_addr)?
                            && saved.iter().any(|x| x.pattern == r.pattern)
                        {
                            moves.push((row.thread.gm_thrid, r.target_container));
                        }
                    }
                    Ok(moves)
                })
                .await?;
            for (id, c) in moves {
                apply_container_via(&s, id, c, "bulk").await?;
            }
        }
        a => return Err(AppError::bad(format!("unknown action `{a}`"))),
    }
    let q = ViewQuery {
        q: field("q").into(),
        domain: field("domain").into(),
        decision: field("filter").into(),
        group: field("group").into(),
    };
    Ok(changed(render(&s, q, false).await?))
}
