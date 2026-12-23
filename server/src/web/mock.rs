//! Mock mode for design reviews: the full app without the token login, every page marked
//! "Mock data". Only the demo example (`server/examples/demo.rs`, `DEMO_MOCK=1`) calls
//! this; the `email` binary always serves `super::router`, and no config key reaches it.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::http::header;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Redirect, Response};

use super::AppState;

static MOCK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// True once [`router`] built the mock app in this process (`/api/v1/meta` `demo`).
pub fn is_mock() -> bool {
    MOCK.load(std::sync::atomic::Ordering::Relaxed)
}

/// Small fixed badge injected into every full HTML page (`.mock-badge` in `app.css`).
pub const BADGE: &str = r#"<div class="mock-badge" role="note" title="Mock mode: fake data, no login, nothing is sent">Mock data</div>"#;

/// The app router with no auth: `/login` redirects to `/`, pages carry the badge.
pub fn router(state: AppState) -> Router {
    MOCK.store(true, std::sync::atomic::Ordering::Relaxed);
    let agents = state.cfg.agent.enabled;
    let mut inner = super::routes();
    if agents {
        inner = inner.merge(crate::agent::oauth::session_routes());
    }
    let mut app = inner
        .layer(middleware::from_fn_with_state(
            state.clone(),
            super::empty::first_run_layer,
        ))
        .layer(middleware::from_fn_with_state(state.clone(), session))
        .layer(middleware::from_fn(badge))
        .layer(tower_http::trace::TraceLayer::new_for_http());
    if agents {
        // Demo only (`DEMO_AGENT=1`): the agent subtree without the proxy secret, which is
        // safe because mock mode refuses a non-loopback address.
        app = app.merge(crate::agent::oauth::open_routes()).merge(
            crate::agent::auth::agent_router(crate::agent::auth::default_mcp())
                .layer(axum::Extension(state.clone())),
        );
    }
    app
        // Same headers as production, so design reviews and Playwright runs see CSP violations.
        .layer(middleware::from_fn_with_state(
            state.clone(),
            super::headers::headers,
        ))
        .with_state(state)
}

/// Session row the mock treats as "this session" (`/security`); the demo seeds it. Without
/// that row a stand-in with no step-up window is used.
pub const SESSION_ID: &str = "mock-session";

/// Stands in for `auth::require_auth`: every request runs as [`SESSION_ID`], so pages that
/// read the current session (`/security`, logout) render.
async fn session(
    axum::extract::State(s): axum::extract::State<AppState>,
    mut req: Request,
    next: Next,
) -> Response {
    let now = crate::db::now_unix();
    let row =
        s.db.call(move |c| crate::db::auth::get_session(c, SESSION_ID, now))
            .await
            .ok()
            .flatten();
    req.extensions_mut().insert(super::session::Current {
        id_hash: SESSION_ID.to_owned(),
        scope: "full".to_owned(),
        stepup_until: row.as_ref().map_or(0, |r| r.stepup_until),
        created: row.map_or(now, |r| r.created),
    });
    next.run(req).await
}

/// Serve the mock router until `shutdown` resolves.
pub async fn serve(
    state: AppState,
    listener: tokio::net::TcpListener,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    axum::serve(listener, router(state))
        .with_graceful_shutdown(shutdown)
        .await
}

/// Where the badge goes in the app shell: after the key-hint bar's spacer, so it flows with
/// the hints and covers nothing.
const HINTS_SPACER: &str = r#"<span class="spacer"></span>"#;

/// Insert `BADGE` into full HTML documents (htmx fragments have no body tag): in the key-hint
/// bar when the page has one, else before `</body>` (fixed corner badge).
pub fn inject(html: &str) -> Option<String> {
    let end = html.rfind("</body>")?;
    let at = html
        .find(HINTS_SPACER)
        .map_or(end, |i| i + HINTS_SPACER.len());
    Some(format!("{}{BADGE}{}", &html[..at], &html[at..]))
}

async fn badge(req: Request, next: Next) -> Response {
    if req.uri().path() == "/login" {
        return Redirect::to("/").into_response();
    }
    let res = next.run(req).await;
    let is_html = res
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/html"));
    if !is_html {
        return res;
    }
    let (mut parts, body) = res.into_parts();
    let Ok(bytes) = to_bytes(body, 16 * 1024 * 1024).await else {
        return axum::http::StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let text = String::from_utf8_lossy(&bytes);
    match inject(&text) {
        Some(out) => {
            parts.headers.remove(header::CONTENT_LENGTH);
            parts.headers.remove(header::ETAG);
            parts.headers.remove(header::LAST_MODIFIED);
            Response::from_parts(parts, Body::from(out))
        }
        None => Response::from_parts(parts, Body::from(bytes)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badge_goes_before_body_end_only_in_documents() {
        let out = inject("<html><body><p>x</p></body></html>").unwrap();
        assert!(out.contains(&format!("<p>x</p>{BADGE}</body>")));
        assert!(inject("<div>fragment</div>").is_none());
        let shell = inject(r#"<body><footer id="hints"><span class="spacer"></span><span>v</span></footer></body>"#).unwrap();
        assert!(shell.contains(&format!(
            r#"<span class="spacer"></span>{BADGE}<span>v</span>"#
        )));
    }
}
