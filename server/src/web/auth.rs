//! Single-user auth: `POST /login` (token) starts a server-side session (`session.rs`);
//! middleware guards everything except the public paths and embedded assets.

use axum::Form;
use axum::extract::{Extension, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Redirect, Response};
use maud::Markup;
use serde::Deserialize;

use super::session::{self, Current};
use super::{AppState, Assets, templates};
use crate::db::{self, auth as db_auth};

/// Reachable without a session (besides embedded assets).
fn is_public(path: &str) -> bool {
    matches!(
        path,
        "/" | "/login"
            | "/healthz"
            | "/auth/passkey/login/start"
            | "/auth/passkey/login/finish"
            | "/auth/password/login"
            | "/auth/enrol"
    ) || Assets::get(path.trim_start_matches('/')).is_some()
}

/// The only paths an `enrol`-scope session reaches.
fn enrol_allowed(path: &str) -> bool {
    matches!(
        path,
        "/logout"
            | "/auth/enrol"
            | "/auth/passkey/register/start"
            | "/auth/passkey/register/finish"
            | "/auth/password"
    )
}

pub async fn require_auth(State(state): State<AppState>, req: Request, next: Next) -> Response {
    // On a non-loopback config the plain name is the pre-A2 token cookie: clear it.
    let legacy = !session::is_loopback_http(&state.cfg.server.base_url)
        && session::read_cookie(req.headers(), session::PLAIN_NAME).is_some();
    let mut res = check(state, req, next).await;
    if legacy {
        res.headers_mut().append(
            header::SET_COOKIE,
            HeaderValue::from_static(session::CLEAR_LEGACY),
        );
    }
    res
}

async fn check(state: AppState, mut req: Request, next: Next) -> Response {
    let path = req.uri().path().to_string();
    if is_public(&path) {
        return next.run(req).await;
    }
    let raw = session::from_headers(req.headers(), &state.cfg.server.base_url).map(str::to_owned);
    let cur = match raw {
        Some(raw) => match state
            .db
            .call(move |c| session::lookup(c, &raw, db::now_unix()))
            .await
        {
            Ok(cur) => cur,
            Err(e) => {
                tracing::warn!(error = %e, "session lookup failed");
                None
            }
        },
        None => None,
    };
    match cur {
        Some(cur) if cur.scope == "full" || enrol_allowed(&path) => {
            req.extensions_mut().insert(cur);
            next.run(req).await
        }
        _ if req.headers().contains_key("hx-request") => StatusCode::UNAUTHORIZED.into_response(),
        _ => Redirect::to("/login").into_response(),
    }
}

pub async fn login_page() -> Markup {
    templates::login(None)
}

#[derive(Deserialize)]
pub struct LoginForm {
    token: String,
}

/// Constant-time equality.
fn ct_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

pub async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(f): Form<LoginForm>,
) -> Response {
    let Ok(token) = state.cfg.auth_token() else {
        return (StatusCode::SERVICE_UNAVAILABLE, "auth token not configured").into_response();
    };
    if !ct_eq(&token, &f.token) {
        return (
            StatusCode::UNAUTHORIZED,
            templates::login(Some("Wrong token")),
        )
            .into_response();
    }
    let base = state.cfg.server.base_url.clone();
    let old = session::from_headers(&headers, &base).map(str::to_owned);
    let set = state
        .db
        .call(move |c| session::rotate(c, &base, old.as_deref(), "full", "token", db::now_unix()))
        .await;
    match set.ok().and_then(|s| HeaderValue::from_str(&s).ok()) {
        Some(v) => {
            let mut res = Redirect::to("/").into_response();
            res.headers_mut().append(header::SET_COOKIE, v);
            res
        }
        None => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// 303 to `/login` that deletes the session cookie.
fn to_login_cleared(state: &AppState) -> Response {
    let mut res = Redirect::to("/login").into_response();
    if let Ok(v) = HeaderValue::from_str(&session::clear_cookie(&state.cfg.server.base_url)) {
        res.headers_mut().append(header::SET_COOKIE, v);
    }
    res
}

/// `POST /logout`: end this session.
pub async fn logout(State(state): State<AppState>, cur: Option<Extension<Current>>) -> Response {
    if let Some(Extension(cur)) = cur
        && let Err(e) = state
            .db
            .call(move |c| db_auth::delete_session(c, &cur.id_hash))
            .await
    {
        tracing::warn!(error = %e, "logout failed");
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    to_login_cleared(&state)
}

/// `POST /sessions/revoke-all`: end every session, this one included.
pub async fn revoke_all(State(state): State<AppState>) -> Response {
    match state.db.call(|c| db_auth::delete_all_sessions(c)).await {
        Ok(n) => {
            tracing::info!(n, "all sessions revoked");
            to_login_cleared(&state)
        }
        Err(e) => {
            tracing::warn!(error = %e, "revoke-all failed");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}
