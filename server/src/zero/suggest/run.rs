//! Accept / dismiss of rule suggestions over `&AppState` (shared by `/api/v1` and the desktop
//! cookie routes), and the suggestion after a desktop container move.

use super::{AcceptIn, AcceptOut, Suggestion};
use crate::db::{now_unix, smart_rules, triage_log};
use crate::web::error::AppError;
use crate::web::{AppState, routes as web_routes};

/// Save the suggestion's smart rule; `apply` runs it on matching mail already here (same core
/// as `POST /smart-rules/{id}/apply`).
pub async fn accept(s: &AppState, a: &AcceptIn) -> Result<AcceptOut, AppError> {
    let key = a.key.trim().to_string();
    let me = web_routes::my_addrs(s);
    let k = key.clone();
    // The display name of the key, for the rule name.
    let name =
        s.db.call(move |c| {
            Ok(
                triage_log::collect(c, now_unix(), &me, Some(std::slice::from_ref(&k)), &[])?
                    .into_iter()
                    .next()
                    .map(|(st, _)| st.name)
                    .unwrap_or_else(|| k.split_once(':').map_or(k.clone(), |(_, v)| v.into())),
            )
        })
        .await?;
    let input = super::rule_input(&key, &name, &a.action, a.days, a.to.as_deref())
        .map_err(AppError::bad)?;
    let rule =
        s.db.call(move |c| Ok(smart_rules::create(c, &input)))
            .await?
            .map_err(|e| match e {
                smart_rules::RuleError::Invalid(m) => AppError::bad(m),
                smart_rules::RuleError::Db(e) => AppError::from(e),
            })?;
    let mut applied = 0;
    if a.apply {
        let compiled = crate::workflow::smart::compile(rule.id, &rule.conditions, &rule.actions)
            .map_err(AppError::bad)?;
        let r = crate::web::workflow_routes::run_rule(s, compiled, false).await?;
        applied = r.changed as i64;
    }
    Ok(AcceptOut {
        rule_id: rule.id,
        applied,
    })
}

/// Silence a key: 30 days, the second time for good. Returns `until`.
pub async fn dismiss(s: &AppState, key: &str) -> Result<i64, AppError> {
    let key = key.trim().to_string();
    if !key.contains(':') {
        return Err(AppError::bad("a key is `kind:value`"));
    }
    Ok(s.db
        .call(move |c| triage_log::dismiss(c, &key, now_unix()))
        .await?)
}

/// The suggestion to show after an action on `gm_thrid` (logged just before), if it crossed a
/// bar. Desktop sends it as `HX-Trigger: {"suggest": ...}`.
pub async fn after(s: &AppState, gm_thrid: i64) -> Result<Option<Suggestion>, AppError> {
    let me = web_routes::my_addrs(s);
    Ok(s.db
        .call(move |c| super::after_action(c, gm_thrid, now_unix(), &me))
        .await?)
}

/// [`after`] for one act over several threads (stack / whole-view bulk).
pub async fn after_many(s: &AppState, ids: Vec<i64>) -> Result<Option<Suggestion>, AppError> {
    let me = web_routes::my_addrs(s);
    Ok(s.db
        .call(move |c| super::after_actions(c, &ids, now_unix(), &me))
        .await?)
}
