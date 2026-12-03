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

/// Small fixed badge injected into every full HTML page (`.mock-badge` in `app.css`).
pub const BADGE: &str = r#"<div class="mock-badge" role="note" title="Mock mode: fake data, no login, nothing is sent">Mock data</div>"#;

/// The app router with no auth: `/login` redirects to `/`, pages carry the badge.
pub fn router(state: AppState) -> Router {
    super::routes()
        .layer(middleware::from_fn(badge))
        .layer(tower_http::trace::TraceLayer::new_for_http())
        .with_state(state)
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

/// Insert `BADGE` before `</body>` of full HTML documents (htmx fragments have no body tag).
pub fn inject(html: &str) -> Option<String> {
    let at = html.rfind("</body>")?;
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
    }
}
