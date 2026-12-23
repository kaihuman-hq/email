//! Agent subtree (r2 D5, plan WP-A): `/mcp`, `/oauth/token`, `/.well-known/oauth-*`.
//! Outside `guard` / `require_auth`; `web::router` mounts it behind `headers` + `proxy_secret`
//! only when `[agent] enabled` (and refuses to start without the proxy secret).
//!
//! [`bearer`] is the only inbound reader of `Authorization` in the server. It inserts the
//! [`Grant`] extension; nothing else does.

use std::net::IpAddr;
use std::time::Duration;

use axum::extract::{Extension, Request};
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use tower::limit::GlobalConcurrencyLimitLayer;
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::timeout::TimeoutLayer;

use super::contract::{AuditRow, Grant};
use super::{audit, net, oauth, pause, tokens};
use crate::db::{self, agent_auth as store};
use crate::web::AppState;

pub const MCP_BODY_LIMIT: usize = 256 * 1024;
pub const TOKEN_BODY_LIMIT: usize = 16 * 1024;
pub const CONCURRENCY: usize = 4;
pub const TIMEOUT: Duration = Duration::from_secs(20);
/// Token endpoint and metadata: own cap and a short timeout (they are unauthenticated).
pub const OPEN_CONCURRENCY: usize = 4;
pub const OPEN_TIMEOUT: Duration = Duration::from_secs(5);

/// Client IP the Pages Function signed (`X-Proxy-Sig`, from `cf-connecting-ip`). Only
/// `guard::proxy_secret` inserts it, after checking the signature; a plain header is never read.
pub fn client_ip(ext: &axum::http::Extensions) -> Option<IpAddr> {
    ext.get::<crate::web::proxy_sig::ProxyIp>()
        .and_then(|p| p.0)
}

fn unauthorized(s: &AppState, presented: bool) -> Response {
    let mut v = format!(
        "Bearer resource_metadata=\"{}\", scope=\"mail.search mail.read\"",
        oauth::resource_metadata_url(s)
    );
    if presented {
        v.push_str(", error=\"invalid_token\"");
    }
    let mut res = (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    if let Ok(hv) = HeaderValue::from_str(&v) {
        res.headers_mut().insert(header::WWW_AUTHENTICATE, hv);
    }
    res
}

fn plain(status: StatusCode, text: &'static str) -> Response {
    (status, text).into_response()
}

/// A query parameter named `access_token` (RFC 6750 2.3, refused here).
fn token_in_query(q: Option<&str>) -> bool {
    q.is_some_and(|q| {
        q.split('&').any(|p| {
            let k = p.split_once('=').map_or(p, |(k, _)| k);
            oauth::parse_form(k)
                .and_then(|v| v.into_iter().next())
                .is_some_and(|(k, _)| k.eq_ignore_ascii_case("access_token"))
                || k.eq_ignore_ascii_case("access_token")
        })
    })
}

/// Bearer check on `/mcp`: header only, SHA-256 lookup, one 401 text, network class, pause (503),
/// suspension (403), `last_used_at`; inserts [`Grant`].
pub async fn bearer(Extension(s): Extension<AppState>, mut req: Request, next: Next) -> Response {
    if token_in_query(req.uri().query()) {
        return plain(StatusCode::BAD_REQUEST, "token in query refused");
    }
    if req.headers().contains_key(header::ORIGIN) {
        return plain(StatusCode::FORBIDDEN, "browser clients are not supported");
    }
    if req.method() != Method::POST {
        return plain(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
    }
    let auth: Vec<&HeaderValue> = req
        .headers()
        .get_all(header::AUTHORIZATION)
        .iter()
        .collect();
    let raw = match auth.as_slice() {
        [] => return unauthorized(&s, false),
        [one] => one
            .to_str()
            .ok()
            .and_then(|v| {
                let (scheme, tok) = v.split_once(' ')?;
                scheme.eq_ignore_ascii_case("bearer").then_some(tok)
            })
            .map(str::trim)
            .filter(|t| !t.is_empty() && t.len() <= 200)
            .map(str::to_owned),
        _ => None,
    };
    let Some(raw) = raw else {
        return unauthorized(&s, true);
    };
    let ip = client_ip(req.extensions());
    let now = db::now_unix();
    let cidrs = s.cfg.agent.anthropic_cidrs.clone();
    let out =
        s.db.call(move |c| -> db::DbResult<Check> {
            let Some(g) = tokens::lookup_bearer(c, &raw, now)? else {
                return Ok(Check::Invalid);
            };
            let row = |event: &'static str| AuditRow {
                grant: "",
                ip,
                event,
                args: "",
                result: "refused",
                items: 0,
                bytes: 0,
            };
            if !net::allowed(&g.net, ip, &cidrs) {
                audit::write(
                    c,
                    &AuditRow {
                        grant: &g.id,
                        ..row("net_refused")
                    },
                    now,
                )?;
                return Ok(Check::Net);
            }
            if g.suspended_at.is_some() {
                return Ok(Check::Suspended);
            }
            if pause::is_paused(c)? {
                return Ok(Check::Paused);
            }
            let first = store::touch_grant(c, &g.id, now)?;
            // Personal tokens: a call from an address this grant never used alerts the owner.
            let new_ip = match ip {
                Some(a) => store::note_ip(c, &g.id, &a.to_string(), now)? && g.personal,
                None => false,
            };
            if new_ip && !first {
                audit::write(
                    c,
                    &AuditRow {
                        grant: &g.id,
                        result: "ok",
                        ..row("new_ip")
                    },
                    now,
                )?;
            }
            if first {
                audit::write(
                    c,
                    &AuditRow {
                        grant: &g.id,
                        result: "ok",
                        ..row("first_use")
                    },
                    now,
                )?;
            }
            Ok(Check::Ok(g, first, new_ip && !first))
        })
        .await;
    let (g, first, new_ip) = match out {
        Ok(Check::Ok(g, first, new_ip)) => (g, first, new_ip),
        Ok(Check::Invalid) => return unauthorized(&s, true),
        Ok(Check::Net) => return plain(StatusCode::FORBIDDEN, "network not allowed"),
        Ok(Check::Suspended) => return plain(StatusCode::FORBIDDEN, "grant suspended"),
        Ok(Check::Paused) => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(serde_json::json!({ "error": "agents paused" })),
            )
                .into_response();
        }
        Err(e) => {
            tracing::warn!(error = %e, "bearer lookup failed");
            return plain(StatusCode::SERVICE_UNAVAILABLE, "try again later");
        }
    };
    let from = ip.map_or(String::new(), |a| format!(" from {a}"));
    if first {
        crate::web::notify_routes::agent_pending(
            &s,
            "Agent access used",
            &format!("{} used its access for the first time{from}.", g.name),
        )
        .await;
    } else if new_ip {
        crate::web::notify_routes::agent_pending(
            &s,
            "Agent token used from a new address",
            &format!(
                "{} (personal token) was used{from} for the first time. If this was not you, revoke it under Agent access.",
                g.name
            ),
        )
        .await;
    }
    req.extensions_mut().insert(Grant {
        id: g.id,
        client_name: g.name,
        scopes: tokens::parse_scopes(&g.scopes),
        expires_at: g.expires_at,
        personal: g.personal,
        ip,
    });
    next.run(req).await
}

enum Check {
    /// Grant, first use, first call from a new address (personal, not the first use).
    Ok(store::GrantRow, bool, bool),
    Invalid,
    Net,
    Suspended,
    Paused,
}

/// The real MCP router (WP-C).
pub fn default_mcp() -> Router<AppState> {
    super::mcp::router()
}

/// The agent subtree around an MCP router (plan 2.1). Needs `Extension<AppState>` from the
/// caller (`web::router` adds it).
pub fn agent_router(mcp: Router<AppState>) -> Router<AppState> {
    // `/mcp`: its own cap of 4, taken only after `bearer` passed (route_layer runs outermost
    // here, so unauthenticated calls never hold an MCP permit).
    let mcp = mcp
        .route_layer(GlobalConcurrencyLimitLayer::new(CONCURRENCY))
        .route_layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            TIMEOUT,
        ))
        // Any method on /mcp reaches `bearer` (GET answers 405 there, after the Origin / query checks).
        .route_layer(middleware::from_fn(bearer))
        .layer(RequestBodyLimitLayer::new(MCP_BODY_LIMIT));
    // Unauthenticated parts: a separate cap and a short timeout (slow bodies cannot starve /mcp).
    let token = Router::new().route(
        "/oauth/token",
        post(oauth::token).layer(RequestBodyLimitLayer::new(TOKEN_BODY_LIMIT)),
    );
    let meta = Router::new()
        .route(
            "/.well-known/oauth-protected-resource",
            get(oauth::protected_resource),
        )
        .route(
            "/.well-known/oauth-protected-resource/mcp",
            get(oauth::protected_resource),
        )
        .route(
            "/.well-known/oauth-authorization-server",
            get(oauth::authorization_server),
        );
    let open = token
        .merge(meta)
        .layer(GlobalConcurrencyLimitLayer::new(OPEN_CONCURRENCY))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            OPEN_TIMEOUT,
        ));
    mcp.merge(open)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_token_detection() {
        assert!(token_in_query(Some("access_token=x")));
        assert!(token_in_query(Some("a=1&ACCESS_TOKEN=x")));
        assert!(token_in_query(Some("a=1&access%5Ftoken=x")));
        assert!(!token_in_query(Some("a=access_token")));
        assert!(!token_in_query(None));
    }
}
