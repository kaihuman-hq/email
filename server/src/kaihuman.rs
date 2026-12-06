//! kaihuman webhook client (spec §7.5). `extracted` comes from the optional AI
//! extraction (cached; `null` when AI is off or fails).

use serde::{Deserialize, Serialize};

use crate::config::resolve_secret;
use crate::db::threads;
use crate::web::{AppState, UiEvent};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromotePayload {
    pub source: String,
    /// Decimal string (u64 does not round-trip through JS numbers).
    pub gm_thrid: String,
    pub deep_link: String,
    pub subject: String,
    pub from: String,
    pub snippet: String,
    pub extracted: Option<serde_json::Value>,
}

#[derive(Debug, thiserror::Error)]
pub enum KaihumanError {
    #[error("kaihuman integration disabled")]
    Disabled,
    #[error("thread {0} not found")]
    NotFound(i64),
    #[error("kaihuman request failed: {0}")]
    Http(String),
    #[error(transparent)]
    Db(#[from] crate::db::DbError),
}

/// Timeouts, no redirects (the bearer token must not follow a redirect elsewhere).
fn kaihuman_client() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap_or_default()
}

/// Push thread `gm_thrid` to kaihuman; returns the stored `kaihuman_ref`.
pub async fn promote(state: &AppState, gm_thrid: i64) -> Result<String, KaihumanError> {
    let cfg = &state.cfg.kaihuman;
    if !cfg.enabled {
        return Err(KaihumanError::Disabled);
    }
    let (thread, latest) = state
        .db
        .call(move |c| {
            Ok((
                threads::get_thread(c, gm_thrid)?,
                threads::latest_message(c, gm_thrid)?,
            ))
        })
        .await?;
    let thread = thread.ok_or(KaihumanError::NotFound(gm_thrid))?;
    let extracted = crate::triage::ai::extract_for_promote(state, gm_thrid).await;
    let payload = PromotePayload {
        source: "email_client".into(),
        gm_thrid: gm_thrid.to_string(),
        deep_link: format!(
            "{}/threads/{gm_thrid}",
            state.cfg.server.base_url.trim_end_matches('/')
        ),
        subject: thread.subject,
        from: latest.map(|m| m.from_addr).unwrap_or_default(),
        snippet: thread.snippet,
        extracted,
    };
    let mut req = kaihuman_client().post(&cfg.webhook_url).json(&payload);
    if !cfg.api_token_env.is_empty() {
        let token =
            resolve_secret(&cfg.api_token_env).map_err(|e| KaihumanError::Http(e.to_string()))?;
        req = req.bearer_auth(token);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| KaihumanError::Http(format!("request failed: {}", e.without_url())))?;
    if !resp.status().is_success() {
        return Err(KaihumanError::Http(format!(
            "webhook returned {}",
            resp.status()
        )));
    }
    let body: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| KaihumanError::Http(format!("bad response: {}", e.without_url())))?;
    let reference = match body.get("id") {
        Some(serde_json::Value::String(s)) if !s.is_empty() => s.clone(),
        Some(serde_json::Value::Number(n)) => n.to_string(),
        _ => return Err(KaihumanError::Http("response has no `id`".into())),
    };
    let r = reference.clone();
    state
        .db
        .call(move |c| threads::set_kaihuman_ref(c, gm_thrid, &r))
        .await?;
    let _ = state.ui_tx.send(UiEvent::ThreadUpdated { gm_thrid });
    Ok(reference)
}
