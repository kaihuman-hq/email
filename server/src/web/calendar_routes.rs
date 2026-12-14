//! `/calendar`: shell page, JSON events API, Google connect / disconnect (docs/workflow-api.md,
//! "Calendar"). Upstream bodies, URLs and tokens never reach a response or a log.

use axum::body::Bytes;
use axum::extract::{Extension, Path, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use maud::Markup;
use serde::Deserialize;
use serde_json::{Value, json};
use tower_http::limit::RequestBodyLimitLayer;

use super::AppState;
use super::calendar_templates::{self as tpl, Mode};
use super::session::Current;
use crate::calendar::Source;
use crate::calendar::model::EventInput;
use crate::calendar::oauth;
use crate::calendar::recur::Scope;
use crate::calendar::store::{self, CalErr};
use crate::config::resolve_secret;
use crate::db::{self, auth as db_auth};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/calendar", get(shell))
        .route("/calendar/events", get(list).post(create))
        .route("/calendar/events/{id}", get(one).post(update))
        .route("/calendar/events/{id}/delete", post(remove))
        .route("/calendar/events/{id}/rsvp", post(rsvp))
        .route("/calendar/connect", get(connect))
        .route("/calendar/oauth/callback", get(callback))
        .route("/calendar/disconnect", post(disconnect))
        .layer(RequestBodyLimitLayer::new(64 * 1024))
}

fn err_json(status: StatusCode, code: &str, msg: Option<&str>) -> Response {
    let mut v = json!({ "error": code });
    if let Some(m) = msg {
        v["message"] = json!(m);
    }
    (status, Json(v)).into_response()
}

impl IntoResponse for CalErr {
    fn into_response(self) -> Response {
        match self {
            CalErr::Invalid(m) => err_json(StatusCode::BAD_REQUEST, "invalid", Some(&m)),
            CalErr::ReadOnly => err_json(StatusCode::CONFLICT, "read_only", None),
            CalErr::NotConnected => err_json(StatusCode::CONFLICT, "not_connected", None),
            CalErr::Changed => err_json(StatusCode::CONFLICT, "changed", None),
            CalErr::NotFound => err_json(StatusCode::NOT_FOUND, "not_found", None),
            CalErr::Google(reason) => err_json(StatusCode::BAD_GATEWAY, "google", Some(&reason)),
            CalErr::Internal => err_json(StatusCode::INTERNAL_SERVER_ERROR, "internal", None),
        }
    }
}

// ---- shell ----

#[derive(Deserialize)]
struct ShellQuery {
    v: Option<String>,
    d: Option<String>,
}

fn date_ok(d: &str) -> bool {
    let b = d.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

async fn shell(State(s): State<AppState>, Query(q): Query<ShellQuery>) -> Markup {
    let view =
        q.v.as_deref()
            .filter(|v| matches!(*v, "day" | "week" | "month"))
            .unwrap_or("week");
    let today = crate::calendar::rfc3339_utc(db::now_unix())[..10].to_string();
    let date = q.d.filter(|d| date_ok(d)).unwrap_or(today);
    let (src, _) = store::load_source(&s).await;
    let mode = match src {
        _ if !s.cfg.calendar.enabled => Mode::NotConfigured,
        Source::Connected { .. } => Mode::Connected,
        Source::Off => Mode::NotConnected,
        Source::Feed(_) | Source::Legacy(_) => Mode::ReadOnly,
    };
    let can_connect = connect_ready(&s).is_some();
    tpl::page(view, &date, mode, can_connect)
}

// ---- JSON ----

#[derive(Deserialize)]
struct ListQuery {
    from: Option<i64>,
    to: Option<i64>,
    fresh: Option<String>,
}

async fn list(
    State(s): State<AppState>,
    Query(q): Query<ListQuery>,
) -> Result<Json<Value>, CalErr> {
    let (Some(from), Some(to)) = (q.from, q.to) else {
        return Err(CalErr::Invalid("from and to are required".into()));
    };
    let fresh = matches!(q.fresh.as_deref(), Some("1" | "true"));
    let l = store::events(&s, from, to, fresh).await?;
    Ok(Json(json!({
        "connected": l.connected,
        "writable": l.writable,
        "tz": l.tz,
        "synced_at": l.synced_at,
        "stale": l.stale,
        "events": l.events,
    })))
}

async fn one(State(s): State<AppState>, Path(id): Path<String>) -> Result<Json<Value>, CalErr> {
    let ev = store::get_one(&s, &id).await?;
    Ok(Json(json!(ev)))
}

fn body(b: &Bytes) -> Result<Value, CalErr> {
    match serde_json::from_slice::<Value>(b) {
        Ok(v @ Value::Object(_)) => Ok(v),
        _ => Err(CalErr::Invalid("body must be a JSON object".into())),
    }
}

fn input(v: &Value) -> Result<EventInput, CalErr> {
    serde_json::from_value(v.clone()).map_err(|_| CalErr::Invalid("bad event".into()))
}

fn notify(v: &Value) -> bool {
    v["notify"].as_bool() == Some(true)
}

fn scope(v: &Value, allowed: &[Scope]) -> Result<Scope, CalErr> {
    let sc = match v["scope"].as_str() {
        None => Scope::This,
        Some(s) => Scope::parse(s).ok_or_else(|| CalErr::Invalid("bad scope".into()))?,
    };
    if allowed.contains(&sc) {
        Ok(sc)
    } else {
        Err(CalErr::Invalid("bad scope".into()))
    }
}

fn etag(v: &Value) -> Option<String> {
    v["etag"]
        .as_str()
        .filter(|e| !e.is_empty() && e.len() < 256)
        .map(str::to_string)
}

async fn create(State(s): State<AppState>, b: Bytes) -> Result<Json<Value>, CalErr> {
    let v = body(&b)?;
    let ev = store::create(&s, input(&v)?, notify(&v)).await?;
    Ok(Json(json!(ev)))
}

async fn update(
    State(s): State<AppState>,
    Path(id): Path<String>,
    b: Bytes,
) -> Result<Json<Value>, CalErr> {
    let v = body(&b)?;
    let sc = scope(&v, &[Scope::This, Scope::Following, Scope::All])?;
    let ev = store::update(&s, &id, input(&v)?, etag(&v), sc, notify(&v)).await?;
    Ok(Json(json!(ev)))
}

async fn remove(
    State(s): State<AppState>,
    Path(id): Path<String>,
    b: Bytes,
) -> Result<Json<Value>, CalErr> {
    let v = if b.is_empty() { json!({}) } else { body(&b)? };
    let sc = scope(&v, &[Scope::This, Scope::Following, Scope::All])?;
    store::delete(&s, &id, etag(&v), sc, notify(&v)).await?;
    Ok(Json(json!({"ok": true})))
}

async fn rsvp(
    State(s): State<AppState>,
    Path(id): Path<String>,
    b: Bytes,
) -> Result<Json<Value>, CalErr> {
    let v = body(&b)?;
    let sc = scope(&v, &[Scope::This, Scope::All])?;
    let answer = v["answer"].as_str().unwrap_or("");
    let ev = store::rsvp(&s, &id, answer, sc).await?;
    // The event's invite mail is handled too: its thread moves to Done (`moved`, or null).
    let uid = ev.ical_uid.clone();
    let thrid =
        s.db.call(move |c| crate::workflow::rsvp_done::thread_of_uid(c, &uid))
            .await
            .ok()
            .flatten();
    let mut moved = Value::Null;
    if let Some(thrid) = thrid
        && let Some(m) = crate::workflow::rsvp_done::moved(
            crate::workflow::rsvp_done::after_answer(&s, thrid).await,
        )
    {
        moved = json!({"from": m.from, "to": m.to, "thrid": thrid.to_string()});
    }
    let mut out = json!(ev);
    if let Some(o) = out.as_object_mut() {
        o.insert("moved".into(), moved);
    }
    Ok(Json(out))
}

// ---- connect / disconnect ----

fn stepped(cur: &Option<Extension<Current>>) -> Option<&Current> {
    let c = &cur.as_ref()?.0;
    (c.scope == "full" && c.stepup_until > db::now_unix()).then_some(c)
}

/// `(client id, client secret, redirect uri)` when the connect flow can run.
fn connect_ready(s: &AppState) -> Option<(String, String, String)> {
    let c = &s.cfg.calendar;
    let origin = c.public_origin.trim().trim_end_matches('/');
    if !c.enabled || !origin.starts_with("http") {
        return None;
    }
    resolve_secret(&c.token_key_env).ok()?;
    Some((
        resolve_secret(&c.client_id_env).ok()?,
        resolve_secret(&c.client_secret_env).ok()?,
        format!("{origin}/calendar/oauth/callback"),
    ))
}

fn found(to: &str) -> Response {
    let mut r = StatusCode::FOUND.into_response();
    if let Ok(v) = HeaderValue::from_str(to) {
        r.headers_mut().insert(header::LOCATION, v);
    }
    r
}

fn page_msg(status: StatusCode, msg: &str) -> Response {
    (status, msg.to_string()).into_response()
}

async fn connect(State(s): State<AppState>, cur: Option<Extension<Current>>) -> Response {
    let Some(c) = stepped(&cur) else {
        return found("/security?err=stepup");
    };
    let Some((client_id, _, redirect)) = connect_ready(&s) else {
        return page_msg(StatusCode::CONFLICT, "Calendar sign-in is not configured");
    };
    let state = oauth::issue_state(&c.id_hash, db::now_unix());
    let challenge = oauth::challenge_s256(&oauth::verifier_for(&state));
    found(&oauth::auth_url(
        &s.cfg.calendar.auth_url,
        &client_id,
        &redirect,
        &state,
        &challenge,
    ))
}

#[derive(Deserialize)]
struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

async fn callback(
    State(s): State<AppState>,
    cur: Option<Extension<Current>>,
    Query(q): Query<CallbackQuery>,
) -> Response {
    let bad = |m: &str| page_msg(StatusCode::BAD_REQUEST, m);
    let Some(Extension(c)) = cur.filter(|c| c.0.scope == "full") else {
        return page_msg(StatusCode::FORBIDDEN, "Sign in first");
    };
    let now = db::now_unix();
    let Some(st) = q.state.as_deref().filter(|x| x.len() < 512) else {
        return bad("Invalid state");
    };
    let Some(o) = oauth::open_state(st, &c.id_hash, now) else {
        return bad("Invalid state");
    };
    let nonce = o.nonce.clone();
    let mark =
        s.db.call(move |conn| db_auth::mark_challenge_used(conn, &nonce, o.expires, now))
            .await;
    if !matches!(mark, Ok(db_auth::ChallengeMark::Fresh)) {
        return bad("Invalid state");
    }
    if q.error.is_some() {
        return found("/#calendar");
    }
    let Some(code) = q
        .code
        .as_deref()
        .filter(|x| !x.is_empty() && x.len() < 2048)
    else {
        return bad("Missing code");
    };
    let Some((id, secret, redirect)) = connect_ready(&s) else {
        return page_msg(StatusCode::CONFLICT, "Calendar sign-in is not configured");
    };
    let verifier = oauth::verifier_for(st);
    let (refresh, scope) =
        match store::exchange_code(&s.cfg.calendar, (&id, &secret), code, &verifier, &redirect)
            .await
        {
            Ok(r) => r,
            Err(_) => return page_msg(StatusCode::BAD_GATEWAY, "Google sign-in failed"),
        };
    if !oauth::scope_ok(&scope) {
        return bad("Google did not grant the calendar permission");
    }
    match store::put_account(&s, &refresh, &scope, "", "").await {
        Ok(()) => found("/#calendar"),
        Err(_) => page_msg(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Could not store the account",
        ),
    }
}

async fn disconnect(State(s): State<AppState>, cur: Option<Extension<Current>>) -> Response {
    if stepped(&cur).is_none() {
        return err_json(
            StatusCode::FORBIDDEN,
            "stepup",
            Some("Confirm with a passkey first"),
        );
    }
    match store::drop_account(&s).await {
        Ok(tok) => {
            if let Some(t) = tok {
                store::revoke(&s.cfg.calendar, &t).await;
            }
            Json(json!({"ok": true})).into_response()
        }
        Err(e) => e.into_response(),
    }
}
