//! Axum router, shared `AppState`, embedded static assets.

pub mod agent_admin;
pub mod agent_admin_templates;
pub mod agent_draft_routes;
pub mod agent_env;
pub mod agent_help;
pub mod ai_routes;
pub mod ai_templates;
pub mod api;
pub mod attachment_templates;
pub mod attachments;
pub mod auth;
pub mod auth_routes;
pub mod auth_templates;
pub mod bulk_routes;
pub mod calendar_routes;
pub mod calendar_templates;
pub mod category_routes;
pub mod category_templates;
pub mod compose;
pub mod compose_extra;
pub mod compose_extra_templates;
pub mod delete_after_routes;
pub mod dev_routes;
pub mod draft_routes;
pub mod empty;
pub mod error;
pub mod export_routes;
pub mod filter_templates;
pub mod github_routes;
pub mod guard;
pub mod headers;
pub mod help;
pub mod home;
pub mod identity_routes;
pub mod mock;
pub mod move_routes;
pub mod notify_routes;
pub mod overview;
pub mod project_routes;
pub mod project_templates;
pub mod proposal_routes;
pub mod proposal_templates;
pub mod proxy_sig;
pub mod reply_templates;
pub mod resend_routes;
pub mod routes;
pub mod rule_runs_routes;
pub mod rules_routes;
pub mod rules_templates;
pub mod search_extra;
pub mod search_templates;
pub mod security_routes;
pub mod session;
pub mod settings_routes;
pub mod signature_routes;
pub mod sse;
pub mod stack_routes;
pub mod state_routes;
pub mod state_templates;
pub mod suggest_routes;
pub mod sweep_count;
pub mod sweep_routes;
pub mod sweep_templates;
pub mod sync_routes;
pub mod templates;
pub mod today;
pub mod trash_routes;
pub mod upload_routes;
mod view_bulk_routes;
pub mod workflow_routes;
pub mod workflow_templates;
pub mod zen;
pub mod zero_routes;

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::http::StatusCode;
use axum::middleware;
use axum::routing::{delete, get, post};
use tokio::sync::{broadcast, mpsc};
use tower::limit::ConcurrencyLimitLayer;
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::timeout::TimeoutLayer;

use crate::config::Config;
use crate::db::Db;
use crate::imap::ImapCommand;
use crate::sender::SenderRegistry;
pub use sse::UiEvent;

/// Shared state handed to every task and handler. Cheap to clone.
#[derive(Clone)]
pub struct AppState {
    pub cfg: Arc<Config>,
    pub db: Db,
    pub senders: Arc<SenderRegistry>,
    pub ui_tx: broadcast::Sender<UiEvent>,
    pub imap_tx: mpsc::Sender<ImapCommand>,
}

/// Built frontend (`web/dist`), embedded at compile time in release builds.
#[derive(rust_embed::RustEmbed)]
#[folder = "../web/dist"]
#[allow_missing = true]
pub struct Assets;

/// URL of an embedded asset with a content-hash query, so browsers drop stale cached copies.
pub fn asset_url(path: &str) -> String {
    match Assets::get(path) {
        Some(f) => {
            let h = f.metadata.sha256_hash();
            let v: String = h[..6].iter().map(|b| format!("{b:02x}")).collect();
            format!("/{path}?v={v}")
        }
        None => format!("/{path}"),
    }
}

/// Build id of the embedded web bundle (content hashes of `app.css` + `app.js`), empty without a
/// build. The shell carries it (`meta[name=app-build]`, [`stamp_build`]) and every answer sends it
/// as `X-App-Build` (`headers.rs`), so a tab opened before a deploy (old styles, new fragments) can
/// tell and reload (`web/src/build-check.ts`).
pub fn build_id() -> &'static str {
    static ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ID.get_or_init(|| {
        ["assets/app.css", "assets/app.js"]
            .iter()
            .filter_map(|p| Assets::get(p))
            .flat_map(|f| f.metadata.sha256_hash()[..4].to_vec())
            .map(|b| format!("{b:02x}"))
            .collect()
    })
}

/// Puts `<meta name="app-build">` right after `<head>` (nothing when `id` is empty).
pub fn stamp_build(html: &str, id: &str) -> String {
    if id.is_empty() {
        return html.to_string();
    }
    html.replacen(
        "<head>",
        &format!("<head><meta name=\"app-build\" content=\"{id}\">"),
        1,
    )
}

/// Puts `<meta name="kaihuman-app-url">` after `<head>`: the console "Todo in kaihuman" (`p`) opens.
pub fn stamp_kaihuman(html: &str, app_url: &str) -> String {
    let v = app_url
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;");
    html.replacen(
        "<head>",
        &format!("<head><meta name=\"kaihuman-app-url\" content=\"{v}\">"),
        1,
    )
}

/// Embedded `index.html` links the fixed-name bundles (`/assets/app.js`, `app.css`) without a version.
/// A copy cached at the edge or in a browser then outlived a deploy (production kept a pre-calendar
/// `app.js`, so `g k` did nothing). `app.css` gets the content-hash query via `ver` (`asset_url`).
/// `app.js` does not (v21): lazy chunks import `../app.js`, and a module URL with another query is a
/// second copy of the whole app. It is served `no-cache` instead ([`asset_cache_control`]).
pub fn version_shell_assets(html: &str, ver: impl Fn(&str) -> String) -> String {
    let p = "assets/app.css";
    html.replace(&format!("\"/{p}\""), &format!("\"{}\"", ver(p)))
        .replace(&format!("'/{p}'"), &format!("'{}'", ver(p)))
}

/// Full application router (spec §8 + `/login`, `/healthz`), behind the token auth.
/// Panics on a start error ([`try_router`]); `serve` uses `try_router`.
pub fn router(state: AppState) -> Router {
    try_router(state).unwrap_or_else(|e| panic!("{e}"))
}

/// Refusal to start (plan WP-A): agents enabled without the proxy secret.
#[derive(Debug, thiserror::Error)]
#[error(
    "[agent] enabled = true needs the proxy secret (server.proxy_secret_env); refusing to start"
)]
pub struct AgentStartError;

/// [`router`] that returns the start error instead of panicking.
pub fn try_router(state: AppState) -> Result<Router, AgentStartError> {
    let secret = match crate::config::resolve_secret(&state.cfg.server.proxy_secret_env) {
        Ok(s) => Some(s),
        Err(_) => {
            // Not the error text: a misconfigured `*_env` may hold a pasted value.
            tracing::warn!("proxy secret env var not resolved; proxy-secret check is off");
            None
        }
    };
    let on = secret.as_deref().is_some_and(|s| !s.trim().is_empty());
    tracing::info!("proxy-secret check {}", if on { "on" } else { "off" });
    if let Ok(token) = state.cfg.auth_token() {
        auth::warn_short_token(&token);
    }
    router_with_mcp(
        state,
        secret,
        REQUEST_TIMEOUT,
        crate::agent::auth::default_mcp(),
    )
}

/// [`router`] with the proxy secret injected (`None`: open). Tests use this to avoid env races.
pub fn router_with_proxy_secret(state: AppState, secret: Option<String>) -> Router {
    router_with_limits(state, secret, REQUEST_TIMEOUT)
}

/// [`router_with_proxy_secret`] with the request timeout injected (tests use a short one).
pub fn router_with_limits(state: AppState, secret: Option<String>, timeout: Duration) -> Router {
    router_with_mcp(state, secret, timeout, crate::agent::auth::default_mcp())
        .unwrap_or_else(|e| panic!("{e}"))
}

/// The full router with a given MCP router in the agent subtree (`[agent] enabled` only).
/// Layers, outer to inner: `headers`, then either the web stack (`trace`, `proxy_secret`,
/// `guard`, `require_auth`) or the agent subtree (`proxy_secret`, its own limits, `bearer`
/// on `/mcp`). No route is in both, so no path accepts both a cookie and a bearer token.
pub fn router_with_mcp(
    state: AppState,
    secret: Option<String>,
    timeout: Duration,
    mcp: Router<AppState>,
) -> Result<Router, AgentStartError> {
    let agents = state.cfg.agent.enabled;
    if agents && !secret.as_deref().is_some_and(|s| !s.trim().is_empty()) {
        return Err(AgentStartError);
    }
    // The break-glass window (A9) runs from the first router build, i.e. process start.
    auth_routes::start_enrol_window(std::time::Instant::now());
    let secret: Option<Arc<str>> = secret.map(Arc::from);
    let proxy = guard::ProxySecret {
        secret: secret.clone(),
        legacy: true,
    };
    let mut inner = routes_with(timeout);
    if agents {
        inner = inner.merge(crate::agent::oauth::session_routes());
    }
    let mut web = inner
        .layer(middleware::from_fn_with_state(
            state.clone(),
            empty::first_run_layer,
        ))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            auth::require_auth,
        ));
    if agents {
        // `/oauth/authorize` stores the request before any sign-in: no `require_auth`.
        web = web.merge(
            crate::agent::oauth::open_routes().layer(TimeoutLayer::with_status_code(
                StatusCode::REQUEST_TIMEOUT,
                timeout,
            )),
        );
    }
    let mut app = web
        .layer(middleware::from_fn_with_state(state.clone(), guard::guard))
        .layer(middleware::from_fn_with_state(
            proxy.clone(),
            guard::proxy_secret,
        ))
        .layer(tower_http::trace::TraceLayer::new_for_http());
    if agents {
        app = app.merge(
            crate::agent::auth::agent_router(mcp)
                .layer(axum::Extension(state.clone()))
                .layer(middleware::from_fn_with_state(
                    guard::ProxySecret {
                        secret,
                        legacy: false,
                    },
                    guard::proxy_secret,
                )),
        );
    }
    Ok(app
        .layer(middleware::from_fn_with_state(
            state.clone(),
            headers::headers,
        ))
        .with_state(state))
}

/// Every route, without auth or tracing layers. `router` adds the auth; only the demo
/// example's mock mode (`mock::router`) serves it without.
fn routes() -> Router<AppState> {
    routes_with(REQUEST_TIMEOUT)
}

/// Request timeout for everything except the `/events` stream (round 3, D11).
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// Concurrent requests served at once (the `/events` stream does not count).
const MAX_CONCURRENT: usize = 64;
/// Body limit on `/login*`.
const LOGIN_BODY_LIMIT: usize = 16 * 1024;

/// [`routes`] with limits: timeout and concurrency cap on all but `/events` (a long-lived
/// SSE stream must neither time out nor hold a concurrency slot).
fn routes_with(timeout: Duration) -> Router<AppState> {
    let limited = limited_routes()
        .layer(ConcurrencyLimitLayer::new(MAX_CONCURRENT))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            timeout,
        ));
    limited
        .route("/events", get(routes::events))
        .merge(upload_routes::router())
}

fn limited_routes() -> Router<AppState> {
    Router::new()
        .route("/healthz", get(routes::healthz))
        .route("/", get(routes::index))
        .route(
            "/login",
            get(auth::login_page)
                .post(auth::login)
                .layer(RequestBodyLimitLayer::new(LOGIN_BODY_LIMIT)),
        )
        .route("/logout", post(auth::logout))
        .route("/sessions/revoke-all", post(auth::revoke_all))
        .route("/sidebar", get(routes::sidebar))
        .route("/containers/{name}", get(routes::container))
        .route("/threads/{id}", get(routes::thread))
        .route("/threads/{id}/container", post(move_routes::move_thread))
        .route("/view/needs-action", get(routes::needs_action_view))
        .route("/view/label", get(routes::label_view))
        .route("/search", get(routes::search))
        .route(
            "/search/recent",
            get(search_extra::recent).post(search_extra::remember),
        )
        .route("/screener/decide", post(routes::screener_decide))
        .route("/rules", post(move_routes::save_rule))
        .route("/compose", get(compose::compose_form))
        .route("/contacts/suggest", get(compose::suggest_contacts))
        .route("/send", post(compose::send))
        .route("/outbox/{id}", delete(compose::cancel))
        .merge(auth_routes::router())
        .merge(security_routes::router())
        .merge(agent_admin::router())
        .merge(agent_help::router())
        .merge(settings_routes::router())
        .merge(draft_routes::router())
        .merge(agent_draft_routes::router())
        .merge(workflow_routes::router())
        .merge(export_routes::router())
        .merge(github_routes::router())
        .merge(dev_routes::router())
        .merge(rules_routes::router())
        .merge(rule_runs_routes::router())
        .merge(state_routes::router())
        .merge(notify_routes::router())
        .merge(compose_extra::router())
        .merge(signature_routes::router())
        .merge(identity_routes::router())
        .merge(trash_routes::router())
        .merge(stack_routes::router())
        .merge(bulk_routes::router())
        .merge(delete_after_routes::router())
        .merge(view_bulk_routes::router())
        .merge(empty::router())
        .merge(overview::router())
        .merge(today::router())
        .merge(home::router())
        .merge(sweep_routes::router())
        .merge(suggest_routes::router())
        .merge(category_routes::router())
        .merge(zen::router())
        .merge(zero_routes::router())
        .merge(proposal_routes::router())
        .merge(project_routes::router())
        .merge(attachments::router())
        .merge(calendar_routes::router())
        .merge(ai_routes::routes())
        .merge(sync_routes::router())
        .merge(api::router())
        .merge(resend_routes::router())
        .fallback(routes::static_asset)
}

/// Task 3: serve HTTP until `shutdown` resolves.
pub async fn serve(
    state: AppState,
    listener: tokio::net::TcpListener,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    let app = try_router(state).map_err(std::io::Error::other)?;
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown)
        .await
}

/// `Cache-Control` of an embedded file: hashed chunks never change, the rest is revalidated.
pub fn asset_cache_control(path: &str) -> &'static str {
    if path.trim_start_matches('/').starts_with("assets/c/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    }
}

#[cfg(test)]
mod cache_control_tests {
    use super::asset_cache_control;

    #[test]
    fn only_hashed_chunks_are_immutable() {
        assert_eq!(
            asset_cache_control("assets/c/agenda-1a2b3c.js"),
            "public, max-age=31536000, immutable"
        );
        assert_eq!(asset_cache_control("assets/app.js"), "no-cache");
        assert_eq!(asset_cache_control("sw.js"), "no-cache");
        assert_eq!(asset_cache_control("assets/cx.js"), "no-cache");
    }
}

#[cfg(test)]
mod shell_asset_tests {
    use super::version_shell_assets;

    #[test]
    fn shell_bundles_get_a_version_query() {
        let html = r#"<script type="module" src="/assets/app.js"></script><link rel="stylesheet" href="/assets/app.css"><link href="/assets/other.css">"#;
        let out = version_shell_assets(html, |p| format!("/{p}?v=abc"));
        assert!(out.contains(r#"src="/assets/app.js""#), "{out}");
        assert!(out.contains(r#"href="/assets/app.css?v=abc""#), "{out}");
        assert!(out.contains(r#"href="/assets/other.css""#), "{out}");
    }
}

#[cfg(test)]
mod build_tests {
    use super::stamp_build;

    #[test]
    fn stamp_build_adds_one_meta_after_head() {
        let out = stamp_build("<html><head><title>x</title></head><head>", "ab12");
        assert_eq!(
            out,
            "<html><head><meta name=\"app-build\" content=\"ab12\"><title>x</title></head><head>"
        );
        assert_eq!(stamp_build("<head>", ""), "<head>");
    }
}
