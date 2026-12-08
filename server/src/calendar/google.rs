//! Google Calendar API v3 client (events on one calendar). Errors carry a status and a short
//! reason code only: never the upstream body, the URL or a token.

use std::time::Duration;

use reqwest::Method;
use serde_json::Value;

use super::{rfc3339_utc, urlencode};
use crate::config::CalendarConfig;

/// A failed call. `status` 0 = no HTTP answer (network, bad JSON); `reason` is a short code.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("google calendar: {status} {reason}")]
pub struct GoogleError {
    pub status: u16,
    pub reason: String,
}

impl GoogleError {
    fn new(status: u16, reason: &str) -> Self {
        Self {
            status,
            reason: reason.to_string(),
        }
    }
}

/// Retries after 429 / `rateLimitExceeded`: `unit` * 1, 2, 4.
const RETRIES: u32 = 3;
const MAX_PAGES: usize = 20;

#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    base: String,
    cal: String,
    unit: Duration,
}

/// `error.errors[0].reason`, else `error.status`, as a short `[A-Za-z0-9_]` code.
pub fn reason_of(body: &[u8], status: u16) -> String {
    let v: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let e = &v["error"];
    let r = e["errors"][0]["reason"]
        .as_str()
        .or_else(|| e["status"].as_str())
        .filter(|r| {
            (1..=64).contains(&r.len()) && r.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        });
    r.map_or_else(|| format!("http_{status}"), str::to_string)
}

fn rate_limited(status: u16, reason: &str) -> bool {
    status == 429
        || (status == 403 && matches!(reason, "rateLimitExceeded" | "userRateLimitExceeded"))
}

impl Client {
    pub fn new(cfg: &CalendarConfig) -> Self {
        Self::with_backoff(cfg, Duration::from_secs(1))
    }

    /// `unit` = the first backoff sleep (doubles each retry); tests use milliseconds.
    pub fn with_backoff(cfg: &CalendarConfig, unit: Duration) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .unwrap_or_default();
        Self {
            http,
            base: cfg.api_base.trim_end_matches('/').to_string(),
            cal: urlencode(&cfg.calendar_id),
            unit,
        }
    }

    fn events_url(&self, id: Option<&str>) -> Result<String, GoogleError> {
        let mut u = format!("{}/calendars/{}/events", self.base, self.cal);
        if let Some(id) = id {
            if !super::model::valid_id(id) {
                return Err(GoogleError::new(0, "bad_id"));
            }
            u.push('/');
            u.push_str(id);
        }
        Ok(u)
    }

    async fn call(
        &self,
        token: &str,
        method: Method,
        url: &str,
        body: Option<&Value>,
        if_match: Option<&str>,
    ) -> Result<Option<Value>, GoogleError> {
        let mut attempt = 0u32;
        loop {
            let mut r = self.http.request(method.clone(), url).bearer_auth(token);
            if let Some(m) = if_match {
                r = r.header("if-match", m);
            }
            if let Some(b) = body {
                r = r.json(b);
            }
            let resp = r.send().await.map_err(|e| {
                GoogleError::new(0, if e.is_timeout() { "timeout" } else { "network" })
            })?;
            let status = resp.status().as_u16();
            let bytes = resp
                .bytes()
                .await
                .map_err(|_| GoogleError::new(status, "network"))?;
            if (200..300).contains(&status) {
                if bytes.is_empty() {
                    return Ok(None);
                }
                return serde_json::from_slice(&bytes)
                    .map(Some)
                    .map_err(|_| GoogleError::new(status, "bad_json"));
            }
            let reason = reason_of(&bytes, status);
            if rate_limited(status, &reason) && attempt < RETRIES {
                tokio::time::sleep(self.unit * 2u32.pow(attempt)).await;
                attempt += 1;
                continue;
            }
            return Err(GoogleError { status, reason });
        }
    }

    /// Expanded instances in `[from, to)` (UTC seconds), all pages.
    pub async fn list(&self, token: &str, from: i64, to: i64) -> Result<Vec<Value>, GoogleError> {
        let mut out = Vec::new();
        let mut page: Option<String> = None;
        for _ in 0..MAX_PAGES {
            let mut url = format!(
                "{}?timeMin={}&timeMax={}&singleEvents=true&maxResults=2500&showDeleted=false",
                self.events_url(None)?,
                urlencode(&rfc3339_utc(from)),
                urlencode(&rfc3339_utc(to)),
            );
            if let Some(p) = &page {
                url.push_str("&pageToken=");
                url.push_str(&urlencode(p));
            }
            let v = self
                .call(token, Method::GET, &url, None, None)
                .await?
                .ok_or_else(|| GoogleError::new(200, "empty"))?;
            out.extend(v["items"].as_array().cloned().unwrap_or_default());
            match v["nextPageToken"].as_str().filter(|p| !p.is_empty()) {
                Some(p) => page = Some(p.to_string()),
                None => return Ok(out),
            }
        }
        Ok(out)
    }

    pub async fn get(&self, token: &str, id: &str) -> Result<Value, GoogleError> {
        let url = self.events_url(Some(id))?;
        self.call(token, Method::GET, &url, None, None)
            .await?
            .ok_or_else(|| GoogleError::new(200, "empty"))
    }

    fn write_query(notify: bool) -> String {
        format!(
            "sendUpdates={}&conferenceDataVersion=1",
            if notify { "all" } else { "none" }
        )
    }

    pub async fn insert(
        &self,
        token: &str,
        body: &Value,
        notify: bool,
    ) -> Result<Value, GoogleError> {
        let url = format!("{}?{}", self.events_url(None)?, Self::write_query(notify));
        self.call(token, Method::POST, &url, Some(body), None)
            .await?
            .ok_or_else(|| GoogleError::new(200, "empty"))
    }

    pub async fn patch(
        &self,
        token: &str,
        id: &str,
        body: &Value,
        etag: Option<&str>,
        notify: bool,
    ) -> Result<Value, GoogleError> {
        let url = format!(
            "{}?{}",
            self.events_url(Some(id))?,
            Self::write_query(notify)
        );
        self.call(token, Method::PATCH, &url, Some(body), etag)
            .await?
            .ok_or_else(|| GoogleError::new(200, "empty"))
    }

    pub async fn delete(
        &self,
        token: &str,
        id: &str,
        etag: Option<&str>,
        notify: bool,
    ) -> Result<(), GoogleError> {
        let url = format!(
            "{}?sendUpdates={}",
            self.events_url(Some(id))?,
            if notify { "all" } else { "none" }
        );
        self.call(token, Method::DELETE, &url, None, etag)
            .await
            .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Json, Router, http::StatusCode, routing::get};
    use serde_json::json;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    async fn serve(fail_first: usize, hits: Arc<AtomicUsize>) -> CalendarConfig {
        let app = Router::new().route(
            "/calendars/primary/events",
            get(move || {
                let hits = hits.clone();
                async move {
                    let n = hits.fetch_add(1, Ordering::SeqCst);
                    if n < fail_first {
                        (
                            StatusCode::FORBIDDEN,
                            Json(json!({"error":{"errors":[{"reason":"rateLimitExceeded"}],"message":"SECRET text"}})),
                        )
                    } else {
                        (StatusCode::OK, Json(json!({"items":[{"id":"a"}]})))
                    }
                }
            }),
        );
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        CalendarConfig {
            api_base: format!("http://{addr}"),
            calendar_id: "primary".into(),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn backs_off_on_rate_limit_then_succeeds() {
        let hits = Arc::new(AtomicUsize::new(0));
        let cfg = serve(2, hits.clone()).await;
        let c = Client::with_backoff(&cfg, Duration::from_millis(1));
        let items = c.list("t", 0, 86_400).await.unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(hits.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn gives_up_after_three_retries_with_reason_only() {
        let hits = Arc::new(AtomicUsize::new(0));
        let cfg = serve(99, hits.clone()).await;
        let c = Client::with_backoff(&cfg, Duration::from_millis(1));
        let e = c.list("t", 0, 86_400).await.unwrap_err();
        assert_eq!(hits.load(Ordering::SeqCst), 4);
        assert_eq!(e.status, 403);
        assert_eq!(e.reason, "rateLimitExceeded");
        assert!(!format!("{e} {e:?}").contains("SECRET"));
    }

    #[test]
    fn reason_is_short_and_safe() {
        assert_eq!(
            reason_of(br#"{"error":{"status":"NOT_FOUND"}}"#, 404),
            "NOT_FOUND"
        );
        assert_eq!(reason_of(b"<html>boom</html>", 500), "http_500");
        let long = format!(
            r#"{{"error":{{"errors":[{{"reason":"{}"}}]}}}}"#,
            "x".repeat(100)
        );
        assert_eq!(reason_of(long.as_bytes(), 400), "http_400");
        assert_eq!(
            reason_of(br#"{"error":{"errors":[{"reason":"a b"}]}}"#, 400),
            "http_400"
        );
    }

    #[tokio::test]
    async fn bad_id_never_reaches_a_url() {
        let c = Client::new(&CalendarConfig::default());
        assert_eq!(c.get("t", "../x").await.unwrap_err().reason, "bad_id");
    }
}
