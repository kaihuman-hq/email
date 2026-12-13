//! Single-user auth: `POST /login` (token) starts a server-side session (`session.rs`);
//! middleware guards everything except the public paths and embedded assets.

use axum::Form;
use axum::extract::{Extension, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Redirect, Response};
use maud::Markup;
use ring::digest::{SHA256, digest};
use serde::Deserialize;

use super::auth_templates::{self, LOGIN_FAILED};
use super::session::{self, Current};
use super::{AppState, Assets};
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

#[derive(Deserialize)]
pub struct LoginQuery {
    #[serde(default)]
    step: Option<String>,
}

/// The login page for the current state (token set? passkey enrolled?).
async fn login_markup(state: &AppState, password_step: bool, error: Option<&str>) -> Markup {
    let enrolled = match state.db.call(|c| db_auth::passkey_count(c)).await {
        Ok(n) => n > 0,
        Err(e) => {
            tracing::warn!(error = %e, "passkey count failed");
            false
        }
    };
    auth_templates::login(&auth_templates::Login {
        token_on: state.cfg.auth_token().is_ok(),
        enrolled,
        password_step: password_step && enrolled,
        enrol_env: &state.cfg.server.enrol_secret_env,
        error,
    })
}

/// The login page with the generic error and `status` (401 / 429).
pub async fn login_failed(state: &AppState, status: StatusCode) -> Response {
    (status, login_markup(state, false, Some(LOGIN_FAILED)).await).into_response()
}

/// `GET /login` (`?step=password`: the password stage after a passkey).
pub async fn login_page(State(state): State<AppState>, Query(q): Query<LoginQuery>) -> Markup {
    login_markup(&state, q.step.as_deref() == Some("password"), None).await
}

#[derive(Deserialize)]
pub struct LoginForm {
    token: String,
}

/// Token check (L4): SHA-256 both sides, then a constant-time compare of the digests, so
/// neither the content nor the length of the token leaks through timing.
pub(super) fn token_matches(expected: &str, given: &str) -> bool {
    let a = digest(&SHA256, expected.as_bytes());
    let b = digest(&SHA256, given.as_bytes());
    a.as_ref()
        .iter()
        .zip(b.as_ref())
        .fold(0u8, |d, (x, y)| d | (x ^ y))
        == 0
}

pub(super) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Start-up check (no refusal): a short token is easier to guess.
pub fn warn_short_token(token: &str) {
    if token.chars().count() < 32 {
        tracing::warn!("auth token is shorter than 32 characters; use a longer random token");
    }
}

pub async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(f): Form<LoginForm>,
) -> Response {
    // Token login off: refuse before the gate, so these posts never touch it.
    let Ok(token) = state.cfg.auth_token() else {
        tracing::warn!("token login refused: token login is off");
        return login_failed(&state, StatusCode::UNAUTHORIZED).await;
    };
    // Global gate (D1): one attempt per second; anything else is refused unverified.
    let now = now_ms();
    match state
        .db
        .call(move |c| db_auth::attempt_gate(c, db_auth::TOKEN_GATE, now))
        .await
    {
        Ok(true) => {}
        Ok(false) => {
            return login_failed(&state, StatusCode::TOO_MANY_REQUESTS).await;
        }
        Err(e) => {
            tracing::warn!(error = %e, "token gate failed");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    }
    if !token_matches(&token, &f.token) {
        tracing::warn!("token login failed");
        return login_failed(&state, StatusCode::UNAUTHORIZED).await;
    }
    let base = state.cfg.server.base_url.clone();
    let old = session::from_headers(&headers, &base).map(str::to_owned);
    // Once a passkey exists, a token session gets no step-up window: adding a passkey or
    // changing the password then needs a passkey assertion, so a leaked token cannot
    // plant its own factor. With none yet, the login window is the bootstrap step-up.
    let set = state
        .db
        .call(move |c| {
            let stepup = db_auth::passkey_count(c)? == 0;
            session::rotate(
                c,
                &base,
                old.as_deref(),
                "full",
                "token",
                db::now_unix(),
                stepup,
            )
        })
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

/// `POST /sessions/revoke-all`: end every session, this one included, and pause agents
/// (r2 D12; their tokens stay, every agent call answers 503 until the owner resumes).
pub async fn revoke_all(State(state): State<AppState>) -> Response {
    let res = state
        .db
        .call(|c| {
            let tx = c.transaction()?;
            let n = db_auth::delete_all_sessions(&tx)?;
            crate::agent::pause::set_paused(&tx, true)?;
            crate::agent::audit::event(&tx, "", "pause", "revoke all sessions", db::now_unix())?;
            tx.commit()?;
            Ok(n)
        })
        .await;
    match res {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_compare() {
        assert!(token_matches("secret-token", "secret-token"));
        assert!(!token_matches("secret-token", "secret-tokeN"));
        assert!(!token_matches("secret-token", "secret"));
        assert!(!token_matches("secret-token", ""));
    }
}
