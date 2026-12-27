//! Security response headers (round 3, B3 / D8).
//!
//! The CSP keeps `style-src 'unsafe-inline'` and `img-src https:` because mail `srcdoc`
//! frames inherit it (the frame adds its own stricter `<meta>`); scripts stay `'self'`.
//! `Cache-Control: no-store` goes on everything except static assets and `sw.js`.

use axum::extract::{Request, State};
use axum::http::{HeaderValue, header};
use axum::middleware::Next;
use axum::response::Response;

use super::AppState;

pub const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: https:; connect-src 'self'; worker-src 'self'; manifest-src 'self'; font-src 'self'; frame-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

const HSTS: &str = "max-age=31536000; includeSubDomains";

/// Static files (embedded assets, service worker) keep their own caching.
fn is_static(path: &str) -> bool {
    path.starts_with("/assets/")
        || matches!(
            path,
            "/sw.js"
                | "/favicon.svg"
                | "/apple-touch-icon.png"
                | "/theme-init.js"
                | "/manifest.webmanifest"
                | "/icon-192.png"
                | "/icon-512.png"
                | "/offline.html"
                | "/offline.css"
                | "/offline.js"
        )
}

pub async fn headers(State(s): State<AppState>, req: Request, next: Next) -> Response {
    let stat = is_static(req.uri().path());
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    // A handler's own policy (attachment downloads: `sandbox`) wins.
    if !h.contains_key(header::CONTENT_SECURITY_POLICY) {
        h.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(CSP),
        );
    }
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.insert(
        "cross-origin-opener-policy",
        HeaderValue::from_static("same-origin"),
    );
    if s.cfg.server.base_url.trim().starts_with("https://") {
        h.insert(
            header::STRICT_TRANSPORT_SECURITY,
            HeaderValue::from_static(HSTS),
        );
    }
    let build = super::build_id();
    if !stat
        && !build.is_empty()
        && let Ok(v) = HeaderValue::from_str(build)
    {
        h.insert("x-app-build", v);
    }
    // A handler's own policy (the SSE stream's `no-cache`) wins.
    if !stat && !h.contains_key(header::CACHE_CONTROL) {
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    res
}

#[cfg(test)]
mod tests {
    use super::is_static;

    #[test]
    fn offline_page_files_are_static() {
        for p in ["/offline.html", "/offline.css", "/offline.js", "/sw.js"] {
            assert!(is_static(p), "{p}");
        }
        assert!(!is_static("/"));
        assert!(!is_static("/containers/feed"));
    }
}
