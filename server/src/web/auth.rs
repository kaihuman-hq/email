//! Single-user token auth: `POST /login` sets an HttpOnly cookie; middleware
//! guards everything except `/login`, `/healthz`, `/` and embedded assets.

use axum::Form;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Redirect, Response};
use maud::Markup;
use serde::Deserialize;

use super::{AppState, Assets, templates};

pub const COOKIE: &str = "mail_session";

fn hex(s: &str) -> String {
    s.bytes().map(|b| format!("{b:02x}")).collect()
}

/// Constant-time equality.
fn ct_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

fn cookie_value(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    raw.split(';')
        .filter_map(|p| p.trim().split_once('='))
        .find(|(k, _)| *k == COOKIE)
        .map(|(_, v)| v.to_string())
}

fn is_public(path: &str) -> bool {
    matches!(path, "/" | "/login" | "/healthz")
        || Assets::get(path.trim_start_matches('/')).is_some()
}

pub async fn require_auth(State(state): State<AppState>, req: Request, next: Next) -> Response {
    if is_public(req.uri().path()) {
        return next.run(req).await;
    }
    let ok = match (state.cfg.auth_token(), cookie_value(req.headers())) {
        (Ok(token), Some(c)) => ct_eq(&hex(&token), &c),
        _ => false,
    };
    if ok {
        return next.run(req).await;
    }
    if req.headers().contains_key("hx-request") {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    Redirect::to("/login").into_response()
}

pub async fn login_page() -> Markup {
    templates::login(None)
}

#[derive(Deserialize)]
pub struct LoginForm {
    token: String,
}

pub async fn login(State(state): State<AppState>, Form(f): Form<LoginForm>) -> Response {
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
    let secure = if state.cfg.server.base_url.starts_with("https") {
        "; Secure"
    } else {
        ""
    };
    let cookie = format!(
        "{COOKIE}={}; HttpOnly; SameSite=Lax; Path=/; Max-Age=2592000{secure}",
        hex(&token)
    );
    let mut res = Redirect::to("/").into_response();
    if let Ok(v) = HeaderValue::from_str(&cookie) {
        res.headers_mut().insert(header::SET_COOKIE, v);
    }
    res
}
