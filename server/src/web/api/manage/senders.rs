//! WP-S4 `senders` routes (`docs/plans/mobile2-plan.md`, section 3): sender rules list and
//! manual sender categories.

use axum::extract::{Query, State};
use axum::routing::{get, put};
use axum::{Json, Router};
use serde::Deserialize;

use super::super::conv::{ApiError, ApiResult};
use super::model::{CategoryBody, CategoryState, SenderRuleItem, SenderRules};
use crate::db::{categories, rules};
use crate::web::AppState;
use crate::web::category_routes::set_core;

const PAGE: usize = 50;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/sender-rules", get(sender_rules))
        .route("/senders/category", put(set_category).get(get_category))
}

#[derive(Deserialize)]
struct RulesQuery {
    #[serde(default)]
    q: String,
    #[serde(default)]
    after: String,
}

/// Rules ordered by pattern; `after` = last pattern of the previous page.
async fn sender_rules(
    State(s): State<AppState>,
    Query(q): Query<RulesQuery>,
) -> ApiResult<Json<SenderRules>> {
    let after = q.after.trim().to_ascii_lowercase();
    let f = rules::RuleFilter {
        q: q.q,
        ..Default::default()
    };
    let (items, more) =
        s.db.call(move |c| {
            let mut list: Vec<_> = rules::filter_rules(c, &f)?
                .into_iter()
                .filter(|r| after.is_empty() || r.pattern > after)
                .collect();
            let more = list.len() > PAGE;
            list.truncate(PAGE);
            let mut out = Vec::new();
            for r in list {
                let n: i64 = match r.pattern.strip_prefix('@') {
                    Some(d) => c.query_row(
                        "SELECT COALESCE(sum(n), 0) FROM sender_stats \
                         WHERE substr(addr, -length(?1)) = ?1",
                        [format!("@{d}")],
                        |x| x.get(0),
                    )?,
                    None => c
                        .query_row(
                            "SELECT n FROM sender_stats WHERE addr = ?1",
                            [&r.pattern],
                            |x| x.get(0),
                        )
                        .unwrap_or(0),
                };
                let allow = r.action == rules::RuleAction::Allow;
                out.push(SenderRuleItem {
                    addr: r.pattern,
                    decision: r.action.as_str().into(),
                    target: allow.then(|| r.target_container.as_str().to_string()),
                    n,
                });
            }
            Ok((out, more))
        })
        .await?;
    let next = more.then(|| items.last().map(|i| i.addr.clone())).flatten();
    Ok(Json(SenderRules { items, next }))
}

#[derive(Deserialize)]
struct CategoryQuery {
    #[serde(default)]
    addr: String,
}

/// The sender's current category (manual, else auto, else none): the sender sheet shows it.
async fn get_category(
    State(s): State<AppState>,
    Query(q): Query<CategoryQuery>,
) -> ApiResult<Json<CategoryState>> {
    let addr = categories::normalize_pattern(&q.addr)
        .filter(|a| !a.starts_with('@'))
        .ok_or_else(|| ApiError::bad("bad_request", "invalid address"))?;
    Ok(Json(resolve(&s, addr).await?))
}

async fn resolve(s: &AppState, probe: String) -> ApiResult<CategoryState> {
    let found =
        s.db.call(move |c| categories::resolve_many(c, &[&probe]))
            .await?
            .into_values()
            .next();
    Ok(match found {
        Some(sc) => CategoryState {
            category: Some(sc.category.id().into()),
            source: sc.source.as_str().into(),
        },
        None => CategoryState {
            category: None,
            source: "none".into(),
        },
    })
}

async fn set_category(
    State(s): State<AppState>,
    Json(b): Json<CategoryBody>,
) -> ApiResult<Json<CategoryState>> {
    let addr = categories::normalize_pattern(&b.addr)
        .filter(|a| !a.starts_with('@') || b.domain)
        .ok_or_else(|| ApiError::bad("bad_request", "invalid address"))?;
    let pattern = match (b.domain, addr.rsplit_once('@')) {
        (true, Some((_, d))) if !d.is_empty() => format!("@{d}"),
        (true, _) => return Err(ApiError::bad("bad_request", "invalid address")),
        _ => addr.clone(),
    };
    if b.category.as_deref() == Some("clear") {
        return Err(ApiError::bad("bad_request", "unknown category"));
    }
    let cat = b.category.as_deref().unwrap_or("clear").to_string();
    set_core(&s, vec![pattern], &cat).await?;
    // Resolve the address itself (domain fallback included).
    let probe = if addr.starts_with('@') {
        format!("x{addr}")
    } else {
        addr
    };
    Ok(Json(resolve(&s, probe).await?))
}
