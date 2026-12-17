//! Browser notification support: `GET /notify/info?thrid=` tells the client whether a new thread
//! deserves a notification (Screener / Needs answer, newest message not mine) and returns the
//! unread badge count (Screener + Needs answer threads with unread mail).

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::routing::{get, post};
use axum::{Json, Router};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

use super::AppState;
use super::error::{AppError, AppResult};
use super::routes::my_addrs;
use crate::db::push as store;
use crate::db::{now_unix, threads};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/notify/info", get(info))
        .route("/notify/settings", get(get_settings).post(set_settings))
        .route("/notify/pending", get(pending))
        .route("/notify/test", post(test))
        .route("/push/subscribe", post(subscribe))
        .route("/push/unsubscribe", post(unsubscribe))
}

/// `app_kv` key for the notification scope.
pub const SCOPE_KEY: &str = "notify_scope";

/// Current scope: `"important"` (default: Screener + Needs answer) or `"all"`.
pub fn scope(c: &rusqlite::Connection) -> crate::db::DbResult<String> {
    Ok(match store::kv_get(c, SCOPE_KEY)?.as_deref() {
        Some("all") => "all".into(),
        _ => "important".into(),
    })
}

#[derive(Deserialize)]
pub struct InfoQuery {
    thrid: Option<i64>,
}

#[derive(Serialize, Default, Debug, PartialEq, Eq)]
pub struct Info {
    /// Worth a notification.
    pub notify: bool,
    pub from: String,
    pub subject: String,
    pub snippet: String,
    /// Threads with unread mail in Screener + Needs answer.
    pub badge: i64,
}

pub fn compute(
    c: &rusqlite::Connection,
    me: &[String],
    thrid: Option<i64>,
    scope: &str,
) -> crate::db::DbResult<Info> {
    let badge: i64 = c.query_row(
        "SELECT COUNT(*) FROM threads
         WHERE container IN ('screener','needs-answer') AND unread_count > 0 AND trashed_at IS NULL",
        [],
        |r| r.get(0),
    )?;
    let mut out = Info {
        badge,
        ..Info::default()
    };
    let Some(id) = thrid else { return Ok(out) };
    let Some(t) = threads::get_thread(c, id)? else {
        return Ok(out);
    };
    let trashed: bool = c.query_row(
        "SELECT trashed_at IS NOT NULL FROM threads WHERE gm_thrid = ?1",
        [id],
        |r| r.get(0),
    )?;
    let in_scope = if scope == "all" {
        !matches!(t.container.as_str(), "spam" | "trash")
    } else {
        matches!(t.container.as_str(), "screener" | "needs-answer")
    };
    if trashed || t.unread_count == 0 || !in_scope {
        return Ok(out);
    }
    let last: Option<(String, String)> = c
        .query_row(
            "SELECT from_name, from_addr FROM messages WHERE gm_thrid = ?1
             ORDER BY received_at DESC, id DESC LIMIT 1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((name, addr)) = last else {
        return Ok(out);
    };
    if me.iter().any(|m| m.eq_ignore_ascii_case(&addr)) {
        return Ok(out);
    }
    out.notify = true;
    out.from = if name.is_empty() { addr } else { name };
    out.subject = t.subject;
    out.snippet = t.snippet.chars().take(140).collect();
    Ok(out)
}

async fn info(State(s): State<AppState>, Query(q): Query<InfoQuery>) -> AppResult<Json<Info>> {
    let me = my_addrs(&s);
    let out =
        s.db.call(move |c| {
            let sc = scope(c)?;
            compute(c, &me, q.thrid, &sc)
        })
        .await?;
    Ok(Json(out))
}

/// `{"scope","push":{"enabled","public_key","subscriptions"}}`
async fn get_settings(State(s): State<AppState>) -> AppResult<Json<serde_json::Value>> {
    let (sc, n) =
        s.db.call(|c| Ok((scope(c)?, store::count_subscriptions(c)?)))
            .await?;
    let public_key = if s.cfg.push.enabled {
        crate::push::vapid(&s)
            .await
            .map(|v| v.public_key())
            .map_err(|e| {
                tracing::error!(error = %e, "vapid key unavailable");
                AppError(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "push key unavailable".into(),
                )
            })?
    } else {
        String::new()
    };
    Ok(Json(serde_json::json!({
        "scope": sc,
        "push": {"enabled": s.cfg.push.enabled, "public_key": public_key, "subscriptions": n},
    })))
}

#[derive(Deserialize)]
struct ScopeBody {
    scope: String,
}

/// Body is JSON `{"scope"}` or a form `scope=`.
fn parse_body<T: serde::de::DeserializeOwned>(h: &HeaderMap, body: &[u8]) -> AppResult<T> {
    let json = h
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("json"));
    if json {
        serde_json::from_slice(body).map_err(|_| AppError::bad("invalid JSON"))
    } else {
        serde_urlencoded_from(body)
    }
}

fn serde_urlencoded_from<T: serde::de::DeserializeOwned>(body: &[u8]) -> AppResult<T> {
    // Forms here have a single flat string field; decode into a JSON object.
    let text = std::str::from_utf8(body).map_err(|_| AppError::bad("invalid form"))?;
    let mut m = serde_json::Map::new();
    for pair in text.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        m.insert(pct(k), serde_json::Value::String(pct(v)));
    }
    serde_json::from_value(serde_json::Value::Object(m)).map_err(|_| AppError::bad("invalid form"))
}

fn pct(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                let hex = std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(v) => {
                        out.push(v);
                        i += 2;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

async fn set_settings(
    State(s): State<AppState>,
    h: HeaderMap,
    body: axum::body::Bytes,
) -> AppResult<Json<serde_json::Value>> {
    let b: ScopeBody = parse_body(&h, &body)?;
    if !matches!(b.scope.as_str(), "important" | "all") {
        return Err(AppError::bad("scope must be `important` or `all`"));
    }
    let sc = b.scope.clone();
    s.db.call(move |c| store::kv_set(c, SCOPE_KEY, &sc)).await?;
    Ok(Json(serde_json::json!({"scope": b.scope})))
}

#[derive(Deserialize)]
struct Keys {
    p256dh: String,
    auth: String,
}

#[derive(Deserialize)]
struct SubscribeBody {
    endpoint: String,
    keys: Keys,
}

async fn subscribe(
    State(s): State<AppState>,
    Json(b): Json<SubscribeBody>,
) -> AppResult<Json<serde_json::Value>> {
    if !crate::push::endpoint_allowed(&b.endpoint) {
        return Err(AppError::bad(
            "push endpoint must be a known https push service",
        ));
    }
    let sub = store::Subscription {
        endpoint: b.endpoint,
        p256dh: b.keys.p256dh,
        auth: b.keys.auth,
    };
    let n =
        s.db.call(move |c| {
            store::upsert_subscription(c, &sub, now_unix())?;
            store::count_subscriptions(c)
        })
        .await?;
    Ok(Json(serde_json::json!({"subscriptions": n})))
}

#[derive(Deserialize)]
struct UnsubscribeBody {
    endpoint: String,
}

async fn unsubscribe(
    State(s): State<AppState>,
    Json(b): Json<UnsubscribeBody>,
) -> AppResult<Json<serde_json::Value>> {
    let n =
        s.db.call(move |c| {
            store::delete_subscription(c, &b.endpoint)?;
            store::count_subscriptions(c)
        })
        .await?;
    Ok(Json(serde_json::json!({"subscriptions": n})))
}

#[derive(Deserialize)]
struct PendingQuery {
    #[serde(default)]
    since: i64,
}

/// `[{"id","created_at","thrid","title","body"}]`, newest first.
async fn pending(
    State(s): State<AppState>,
    Query(q): Query<PendingQuery>,
) -> AppResult<Json<Vec<store::Note>>> {
    let notes =
        s.db.call(move |c| store::pending_notes(c, q.since, now_unix()))
            .await?;
    Ok(Json(notes))
}

/// `{"pushed": n, "errors": [..]}`
async fn test(State(s): State<AppState>) -> AppResult<Json<serde_json::Value>> {
    s.db.call(|c| {
        store::add_note(
            c,
            now_unix(),
            None,
            "Test notification",
            "Notifications work on this device.",
        )
    })
    .await?;
    // fix3: per device the push service host and HTTP status, shown in the bell diagnostics so the
    // owner can check real FCM / Apple delivery on a device in one click (`docs/deploy.md`).
    let r = crate::push::push_report(&s).await;
    let pushed = r.devices.iter().filter(|d| d.ok).count();
    let errors: Vec<&str> = r
        .error
        .iter()
        .map(String::as_str)
        .chain(r.devices.iter().filter_map(|d| d.error.as_deref()))
        .collect();
    Ok(Json(serde_json::json!({
        "pushed": pushed,
        "errors": errors,
        "enabled": r.enabled,
        "devices": r.devices,
    })))
}

/// Agent events for the bell and push (plan WP-A): a pending note (`/notify/pending`) plus a
/// payload-less push ring. Failures are logged, never fatal.
pub async fn agent_pending(s: &AppState, title: &str, body: &str) {
    let (t, b) = (title.to_string(), body.to_string());
    if let Err(e) =
        s.db.call(move |c| store::add_note(c, now_unix(), None, &t, &b))
            .await
    {
        tracing::warn!(error = %e, "agent note failed");
        return;
    }
    let s = s.clone();
    tokio::spawn(async move {
        crate::push::push_all(&s).await;
    });
}
