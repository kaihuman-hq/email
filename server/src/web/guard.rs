//! Request guard (round 3, D4): fetch-metadata / `Origin` check on every request.
//!
//! `SameSite=Lax` does not stop sibling `*.kaihuman.com` sites, so the browser's own
//! provenance headers decide:
//! - `Sec-Fetch-Site: same-origin` or `none` (typed URL, bookmark): allowed;
//! - any other value: only a top-level `GET` navigation (`Sec-Fetch-Mode: navigate`,
//!   `Sec-Fetch-Dest: document`); the one exception is the kaihuman auth worker's
//!   self-submitting form to `/github/callback` (a cross-site `POST` navigation, protected
//!   by the single-use `state`);
//! - header absent (old clients, tools): `GET` / `HEAD` pass, anything else needs
//!   `Origin == server.base_url`. `Host` is never compared (behind the Pages proxy it is the
//!   Fly host name).
//!
//! `/healthz` is exempt, and so is the mobile API (`/api/v1/`, `auth::is_api`): only a
//! Bearer header authorises it and cookies are ignored there, so a cross-site request
//! carries no ambient credential (`auth::require_auth` answers 401).

use axum::extract::{Request, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use super::AppState;

fn hv<'a>(h: &'a HeaderMap, name: &str) -> Option<&'a str> {
    h.get(name).and_then(|v| v.to_str().ok())
}

/// Pure decision, so the matrix can be tested without a router.
pub fn allowed(method: &Method, path: &str, headers: &HeaderMap, base_url: &str) -> bool {
    if path == "/healthz" || super::auth::is_api(path) {
        return true;
    }
    let safe = matches!(*method, Method::GET | Method::HEAD);
    let Some(site) = hv(headers, "sec-fetch-site") else {
        if safe {
            return true;
        }
        let base = base_url.trim_end_matches('/');
        return hv(headers, "origin").is_some_and(|o| o == base);
    };
    if matches!(site, "same-origin" | "none") {
        return true;
    }
    let navigation = hv(headers, "sec-fetch-mode") == Some("navigate")
        && hv(headers, "sec-fetch-dest") == Some("document");
    navigation && (safe || (*method == Method::POST && path == "/github/callback"))
}

pub async fn guard(State(s): State<AppState>, req: Request, next: Next) -> Response {
    if allowed(
        req.method(),
        req.uri().path(),
        req.headers(),
        &s.cfg.server.base_url,
    ) {
        next.run(req).await
    } else {
        (StatusCode::FORBIDDEN, "cross-origin request").into_response()
    }
}

/// Shared secret of the front proxy (D9); `None` = check off.
#[derive(Clone)]
pub struct ProxySecret(pub Option<std::sync::Arc<str>>);

/// Requires `X-Proxy-Auth` == secret (constant time) when one is set; else 404, empty body.
/// Runs before [`guard`]; `/healthz` is exempt.
pub async fn proxy_secret(State(p): State<ProxySecret>, req: Request, next: Next) -> Response {
    if let Some(secret) = p.0.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let ok = req.uri().path() == "/healthz"
            || req.headers().get("x-proxy-auth").is_some_and(|v| {
                // HMAC both sides: ring's verify compares the tags in constant time.
                let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, b"proxy-auth");
                let want = ring::hmac::sign(&key, secret.as_bytes());
                ring::hmac::verify(&key, v.as_bytes(), want.as_ref()).is_ok()
            });
        if !ok {
            return StatusCode::NOT_FOUND.into_response();
        }
    }
    next.run(req).await
}
