//! Google Calendar agenda strip (spec §7.6 v2): read-only "next N days".

use crate::config::{CalendarConfig, resolve_secret};
use serde_json::Value;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub mod feed;
pub mod google;
pub mod model;
pub mod oauth;
pub mod recur;
pub mod seal;
pub mod store;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AgendaEvent {
    /// Cache id (`cal_events`) when read from a connected account, else empty.
    pub id: String,
    pub summary: String,
    pub day: String,
    pub start: Option<String>,
    pub end: Option<String>,
    pub location: String,
    pub html_link: String,
}

#[derive(Debug, thiserror::Error)]
pub enum CalendarError {
    #[error("calendar disabled")]
    Disabled,
    #[error("calendar request failed: {0}")]
    Http(String),
}

type Secrets = (String, String, String);

const AGENDA_TTL: Duration = Duration::from_secs(300);

struct State {
    agenda: Option<(Vec<AgendaEvent>, Instant)>,
}

static STATE: Mutex<State> = Mutex::new(State { agenda: None });

fn secrets(cfg: &CalendarConfig) -> Option<Secrets> {
    Some((
        resolve_secret(&cfg.client_id_env).ok()?,
        resolve_secret(&cfg.client_secret_env).ok()?,
        resolve_secret(&cfg.refresh_token_env).ok()?,
    ))
}

/// The secret iCal URL (value never logged), when its env var is set.
fn ical_url(cfg: &CalendarConfig) -> Option<String> {
    resolve_secret(&cfg.ical_url_env)
        .ok()
        .filter(|u| !u.trim().is_empty())
}

/// True when enabled and either the secret iCal URL or all three OAuth secrets resolve.
pub fn is_configured(cfg: &CalendarConfig) -> bool {
    cfg.enabled && (ical_url(cfg).is_some() || secrets(cfg).is_some())
}

/// Upcoming events from now to now+days, cached for 5 minutes.
pub async fn agenda(cfg: &CalendarConfig) -> Result<Vec<AgendaEvent>, CalendarError> {
    if !cfg.enabled {
        return Err(CalendarError::Disabled);
    }
    if let Some((ev, at)) = &STATE.lock().unwrap().agenda
        && at.elapsed() < AGENDA_TTL
    {
        return Ok(ev.clone());
    }
    let ev = if let Some(url) = ical_url(cfg) {
        feed::fetch(cfg, &url).await?
    } else {
        let s = secrets(cfg).ok_or_else(|| CalendarError::Http("missing credentials".into()))?;
        agenda_with(cfg, s).await?
    };
    STATE.lock().unwrap().agenda = Some((ev.clone(), Instant::now()));
    Ok(ev)
}

fn http_err(e: impl std::fmt::Display) -> CalendarError {
    CalendarError::Http(e.to_string())
}

/// A reqwest error without its URL (URLs may carry secrets).
pub(crate) fn req_err(e: reqwest::Error) -> CalendarError {
    CalendarError::Http(e.without_url().to_string())
}

/// Where calendar data comes from, best first.
#[derive(Clone)]
pub enum Source {
    /// An account connected in the app: sealed refresh token in the db; writable.
    Connected {
        refresh: oauth::Secret,
        client: (String, String),
    },
    /// The secret iCal URL: read-only.
    Feed(oauth::Secret),
    /// The legacy `GOOGLE_REFRESH_TOKEN` env: reads only (D1: never used for writes).
    Legacy(Secrets),
    /// Nothing configured.
    Off,
}

impl Source {
    pub fn connected(&self) -> bool {
        matches!(self, Source::Connected { .. })
    }
    pub fn writable(&self) -> bool {
        self.connected()
    }
}

/// Pick the source from the config, the stored account (if any) and a secret lookup.
pub fn source_with(
    cfg: &CalendarConfig,
    account: Option<&crate::db::calendar::Account>,
    lookup: &dyn Fn(&str) -> Option<String>,
) -> Source {
    if !cfg.enabled {
        return Source::Off;
    }
    let get = |n: &str| crate::config::resolve_secret_with(n, lookup).ok();
    if let Some(a) = account
        && let (Some(key), Some(id), Some(sec)) = (
            get(&cfg.token_key_env),
            get(&cfg.client_id_env),
            get(&cfg.client_secret_env),
        )
        && let Some(plain) = seal::open(&key, &a.nonce, &a.token)
        && let Ok(refresh) = String::from_utf8(plain)
    {
        return Source::Connected {
            refresh: oauth::Secret::new(refresh),
            client: (id, sec),
        };
    }
    if let Some(u) = get(&cfg.ical_url_env).filter(|u| !u.trim().is_empty()) {
        return Source::Feed(oauth::Secret::new(u));
    }
    if let (Some(a), Some(b), Some(c)) = (
        get(&cfg.client_id_env),
        get(&cfg.client_secret_env),
        get(&cfg.refresh_token_env),
    ) {
        return Source::Legacy((a, b, c));
    }
    Source::Off
}

/// Per-source access tokens, memory only, keyed by source kind + token endpoint.
static TOKENS: Mutex<Vec<(String, String, Instant)>> = Mutex::new(Vec::new());

pub(crate) fn forget_tokens() {
    TOKENS.lock().unwrap().clear();
}

/// An access token for a Google source (`Connected` or `Legacy`). Never logged; errors carry
/// a status only.
pub async fn access_token(cfg: &CalendarConfig, src: &Source) -> Result<String, CalendarError> {
    let (kind, id, secret, refresh) = match src {
        Source::Connected { refresh, client } => ("conn", &client.0, &client.1, refresh.expose()),
        Source::Legacy((i, s, r)) => ("legacy", i, s, r.as_str()),
        _ => return Err(CalendarError::Disabled),
    };
    let key = format!("{kind}|{}", cfg.token_url);
    if let Some((_, t, exp)) = TOKENS.lock().unwrap().iter().find(|(k, ..)| *k == key)
        && Instant::now() < *exp
    {
        return Ok(t.clone());
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(req_err)?;
    let (tok, ttl) = exchange(&client, cfg, id, secret, refresh).await?;
    if ttl > 0 {
        let mut g = TOKENS.lock().unwrap();
        g.retain(|(k, ..)| *k != key);
        g.push((key, tok.clone(), Instant::now() + Duration::from_secs(ttl)));
    }
    Ok(tok)
}

/// Drop the cached access token of a source (after a 401).
pub(crate) fn drop_token(cfg: &CalendarConfig, src: &Source) {
    let kind = if matches!(src, Source::Legacy(_)) {
        "legacy"
    } else {
        "conn"
    };
    let key = format!("{kind}|{}", cfg.token_url);
    TOKENS.lock().unwrap().retain(|(k, ..)| *k != key);
}

async fn exchange(
    client: &reqwest::Client,
    cfg: &CalendarConfig,
    id: &str,
    secret: &str,
    refresh: &str,
) -> Result<(String, u64), CalendarError> {
    let resp = client
        .post(&cfg.token_url)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(format!(
            "client_id={}&client_secret={}&refresh_token={}&grant_type=refresh_token",
            urlencode(id),
            urlencode(secret),
            urlencode(refresh)
        ))
        .send()
        .await
        .map_err(req_err)?;
    if !resp.status().is_success() {
        return Err(CalendarError::Http(format!(
            "token endpoint: {}",
            resp.status()
        )));
    }
    let v: Value = resp.json().await.map_err(req_err)?;
    let tok = v["access_token"]
        .as_str()
        .ok_or_else(|| CalendarError::Http("no access_token in response".into()))?
        .to_string();
    let ttl = v["expires_in"].as_u64().unwrap_or(0).saturating_sub(60);
    Ok((tok, ttl))
}

async fn legacy_token(cfg: &CalendarConfig, s: &Secrets) -> Result<String, CalendarError> {
    access_token(cfg, &Source::Legacy(s.clone())).await
}

/// Fetch without the agenda cache (token cache still applies).
async fn agenda_with(cfg: &CalendarConfig, s: Secrets) -> Result<Vec<AgendaEvent>, CalendarError> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(http_err)?;
    let tok = legacy_token(cfg, &s).await?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = i64::from(cfg.days.clamp(1, 31));
    let url = format!(
        "{}/calendars/{}/events?timeMin={}&timeMax={}&singleEvents=true&orderBy=startTime&maxResults=100",
        cfg.api_base.trim_end_matches('/'),
        urlencode(&cfg.calendar_id),
        urlencode(&rfc3339_utc(now)),
        urlencode(&rfc3339_utc(now + days * 86_400))
    );
    let resp = client
        .get(url)
        .bearer_auth(&tok)
        .send()
        .await
        .map_err(http_err)?;
    if !resp.status().is_success() {
        if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
            drop_token(cfg, &Source::Legacy(s));
        }
        return Err(CalendarError::Http(format!("events: {}", resp.status())));
    }
    let body: Value = resp.json().await.map_err(http_err)?;
    Ok(parse_events(&body))
}

pub(crate) fn urlencode(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

/// Parse a Google events.list body (cancelled events skipped), sorted.
pub fn parse_events(body: &Value) -> Vec<AgendaEvent> {
    let mut out = Vec::new();
    for it in body["items"].as_array().into_iter().flatten() {
        if it["status"].as_str() == Some("cancelled") {
            continue;
        }
        let (day, start, end) = if let Some(dt) = it["start"]["dateTime"].as_str() {
            let Some((day, st)) = split_dt(dt) else {
                continue;
            };
            let en = it["end"]["dateTime"]
                .as_str()
                .and_then(split_dt)
                .map(|x| x.1);
            (day, Some(st), en)
        } else if let Some(d) = it["start"]["date"].as_str() {
            (d.chars().take(10).collect(), None, None)
        } else {
            continue;
        };
        let text = |k: &str| it[k].as_str().unwrap_or("").to_string();
        let summary = text("summary");
        out.push(AgendaEvent {
            id: String::new(),
            summary: if summary.trim().is_empty() {
                "(no title)".into()
            } else {
                summary
            },
            day,
            start,
            end,
            location: text("location"),
            html_link: text("htmlLink"),
        });
    }
    out.sort_by(|a, b| (&a.day, &a.start).cmp(&(&b.day, &b.start)));
    out
}

fn split_dt(s: &str) -> Option<(String, String)> {
    let (d, t) = s.split_once('T')?;
    Some((d.to_string(), t.get(..5)?.to_string()))
}

pub(crate) fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub(crate) fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// Unix seconds -> "YYYY-MM-DDTHH:MM:SSZ".
pub fn rfc3339_utc(ts: i64) -> String {
    let days = ts.div_euclid(86_400);
    let s = ts.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        s / 3600,
        s % 3600 / 60,
        s % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_events() {
        let body = json!({"items": [
            {"summary":"Lunch","start":{"dateTime":"2026-12-02T12:00:00+01:00"},"end":{"dateTime":"2026-12-02T13:00:00+01:00"},"location":"Cafe","htmlLink":"http://l"},
            {"summary":"Holiday","start":{"date":"2026-12-02"},"end":{"date":"2026-12-03"}},
            {"status":"cancelled","summary":"X","start":{"date":"2026-12-02"}},
            {"start":{"dateTime":"2026-12-01T09:30:00+01:00"}}
        ]});
        let ev = parse_events(&body);
        assert_eq!(ev.len(), 3);
        assert_eq!(ev[0].summary, "(no title)");
        assert_eq!(ev[0].start.as_deref(), Some("09:30"));
        assert_eq!(ev[1].summary, "Holiday");
        assert_eq!(ev[1].start, None);
        assert_eq!(ev[2].end.as_deref(), Some("13:00"));
        assert_eq!(ev[2].location, "Cafe");
    }

    #[test]
    fn rfc3339() {
        assert_eq!(rfc3339_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339_utc(1_796_083_200), "2026-12-01T00:00:00Z");
        assert_eq!(days_from_civil(2026, 12, 1) * 86_400, 1_796_083_200);
    }

    #[tokio::test]
    async fn end_to_end_mock() {
        use axum::{
            Json, Router,
            http::Uri,
            routing::{get, post},
        };
        let app = Router::new()
            .route(
                "/token",
                post(|| async { Json(json!({"access_token":"tok","expires_in":3600})) }),
            )
            .fallback(get(|uri: Uri, h: axum::http::HeaderMap| async move {
                assert!(uri.path().starts_with("/calendars/a%40b.com/events"));
                assert_eq!(h["authorization"], "Bearer tok");
                Json(json!({"items":[{"summary":"Hi","start":{"date":"2026-12-02"}}]}))
            }));
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        let cfg = CalendarConfig {
            enabled: true,
            calendar_id: "a@b.com".into(),
            token_url: format!("http://{addr}/token"),
            api_base: format!("http://{addr}"),
            ..Default::default()
        };
        let ev = agenda_with(&cfg, ("i".into(), "s".into(), "r".into()))
            .await
            .unwrap();
        assert_eq!(ev.len(), 1);
        assert_eq!(ev[0].summary, "Hi");
    }
}
