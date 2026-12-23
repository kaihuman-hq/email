//! OAuth 2.1 authorization server for agents (plan 2.3, 2.4; r2 D3, D4).
//!
//! - `/.well-known/oauth-*` and `POST /oauth/token`: agent subtree (`agent::auth::agent_router`),
//!   outside `guard` / `require_auth`, behind the proxy secret.
//! - `GET /oauth/authorize`: web stack without `require_auth` (it stores the request first; a
//!   signed-out owner signs in and `/` sends them on to `/oauth/resume`).
//! - `GET /oauth/resume`, `POST /oauth/consent`: normal web stack (session, `guard`, CSP).
//!
//! Pre-registered confidential clients only, PKCE S256 only, exact redirects, `iss` in every
//! redirect, a bad client or redirect gets an error page (never a redirect).

use std::collections::HashSet;

use axum::body::Bytes;
use axum::extract::{Extension, RawQuery, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use maud::{DOCTYPE, Markup, html};
use serde_json::json;

use super::clients;
use super::contract::Scope;
use super::tokens::{self, Refused};
use crate::db::agent_auth::{self as store, CodeRow, GrantRow, RequestRow};
use crate::db::{self, auth as db_auth};
use crate::web::AppState;
use crate::web::session::{self, Current};
use crate::web::templates::icon;

/// Pending authorize request: 10 minutes.
pub const REQUEST_SECS: i64 = 600;
/// Consent needs a step-up no older than this (plan 1.2 item 9).
pub const FRESH_SECS: i64 = 120;
/// Grant lives the consent page offers (days).
pub const LIVES: [i64; 3] = [1, 7, 30];

pub fn base(s: &AppState) -> String {
    s.cfg
        .server
        .base_url
        .trim()
        .trim_end_matches('/')
        .to_string()
}

pub fn resource(s: &AppState) -> String {
    format!("{}/mcp", base(s))
}

pub fn resource_metadata_url(s: &AppState) -> String {
    format!("{}/.well-known/oauth-protected-resource/mcp", base(s))
}

/// Step-up done within the last 120 s: `stepup_until - 600 >= now - 120`.
pub fn stepup_fresh(cur: &Current, now: i64) -> bool {
    cur.stepup_until > now && cur.stepup_until - session::STEPUP_SECS >= now - FRESH_SECS
}

// ---------- form / query codec ----------

fn hexval(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn pct_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' => {
                let h = hexval(*b.get(i + 1)?)?;
                let l = hexval(*b.get(i + 2)?)?;
                out.push(h << 4 | l);
                i += 2;
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8(out).ok()
}

/// `application/x-www-form-urlencoded` pairs; None on bad encoding.
pub fn parse_form(s: &str) -> Option<Vec<(String, String)>> {
    s.split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            Some((pct_decode(k)?, pct_decode(v)?))
        })
        .collect()
}

/// Single-valued parameters; None when any name repeats (RFC 6749 3.1 / 3.2).
fn single(pairs: &[(String, String)]) -> Option<std::collections::HashMap<&str, &str>> {
    let mut m = std::collections::HashMap::new();
    for (k, v) in pairs {
        if m.insert(k.as_str(), v.as_str()).is_some() {
            return None;
        }
    }
    Some(m)
}

pub fn pct_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn with_params(uri: &str, params: &[(&str, &str)]) -> String {
    let q: Vec<String> = params
        .iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| format!("{k}={}", pct_encode(v)))
        .collect();
    let sep = if uri.contains('?') { '&' } else { '?' };
    format!("{uri}{sep}{}", q.join("&"))
}

// ---------- metadata (plan 2.4) ----------

fn scopes_supported(offline: bool) -> Vec<&'static str> {
    let mut v: Vec<&str> = tokens::ALL_SCOPES.iter().map(|s| s.name()).collect();
    if offline {
        v.push("offline_access");
    }
    v
}

pub async fn protected_resource(State(s): State<AppState>) -> Response {
    Json(json!({
        "resource": resource(&s),
        "authorization_servers": [base(&s)],
        "scopes_supported": scopes_supported(false),
        "bearer_methods_supported": ["header"],
    }))
    .into_response()
}

pub async fn authorization_server(State(s): State<AppState>) -> Response {
    let b = base(&s);
    Json(json!({
        "issuer": b,
        "authorization_endpoint": format!("{b}/oauth/authorize"),
        "token_endpoint": format!("{b}/oauth/token"),
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["client_secret_post"],
        "authorization_response_iss_parameter_supported": true,
        "scopes_supported": scopes_supported(true),
    }))
    .into_response()
}

// ---------- pages ----------

fn page(title: &str, body: Markup, script: bool) -> Markup {
    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                meta name="color-scheme" content="light dark";
                title { (title) }
                link rel="icon" href="/favicon.svg" type="image/svg+xml";
                script src="/theme-init.js" {}
                link rel="stylesheet" href=(crate::web::asset_url("assets/app.css"));
                @if script { (crate::web::auth_templates::auth_script()) }
            }
            body.sec-body {
                main #agent-consent.pane-page.sec.agents { (body) }
            }
        }
    }
}

/// Error page: never a redirect, so a bad client or redirect cannot bounce the browser.
pub fn error_page(status: StatusCode, text: &str) -> Response {
    let body = html! {
        section.sec-card data-section="oauth-error" {
            div.sec-head { h2 { "Agent connection refused" } }
            p data-oauth-error { (text) }
            p { a.btn href="/security/agents" { "Agent access" } }
        }
    };
    (status, page("Agent connection refused", body, false)).into_response()
}

// ---------- request cookie ----------

fn req_cookie_name(base_url: &str) -> &'static str {
    if session::is_loopback_http(base_url) {
        "agent_req"
    } else {
        "__Host-agent_req"
    }
}

fn req_cookie(base_url: &str, raw: &str, max_age: i64) -> String {
    let secure = if session::is_loopback_http(base_url) {
        ""
    } else {
        "Secure; "
    };
    format!(
        "{}={raw}; {secure}HttpOnly; SameSite=Lax; Path=/; Max-Age={max_age}",
        req_cookie_name(base_url)
    )
}

/// Raw pending-request id from the request cookie (64 hex chars).
pub fn req_from_headers(headers: &HeaderMap, base_url: &str) -> Option<String> {
    session::read_cookie(headers, req_cookie_name(base_url))
        .filter(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_owned)
}

fn set_cookie(mut res: Response, cookie: &str) -> Response {
    if let Ok(v) = HeaderValue::from_str(cookie) {
        res.headers_mut().append(header::SET_COOKIE, v);
    }
    res
}

// ---------- authorize ----------

fn challenge_shape(c: &str) -> bool {
    c.len() == 43
        && c.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

/// `GET /oauth/authorize`.
pub async fn authorize(
    State(s): State<AppState>,
    method: axum::http::Method,
    headers: HeaderMap,
    RawQuery(q): RawQuery,
) -> Response {
    // Link prefetchers send HEAD: it must not use up the pairing window.
    if method != axum::http::Method::GET {
        return error_page(
            StatusCode::METHOD_NOT_ALLOWED,
            "Open this link in a browser.",
        );
    }
    let Some(pairs) = parse_form(q.as_deref().unwrap_or("")) else {
        return error_page(StatusCode::BAD_REQUEST, "The request is malformed.");
    };
    let Some(p) = single(&pairs) else {
        return error_page(StatusCode::BAD_REQUEST, "A parameter appears twice.");
    };
    let client_id = p.get("client_id").copied().unwrap_or("").to_string();
    let redirect = p.get("redirect_uri").copied().unwrap_or("").to_string();
    let cid = client_id.clone();
    let client = match s.db.call(move |c| store::get_client(c, &cid)).await {
        Ok(Some(c)) if !c.disabled => c,
        Ok(_) => return error_page(StatusCode::BAD_REQUEST, "Unknown agent client."),
        Err(e) => {
            tracing::warn!(error = %e, "authorize: client lookup failed");
            return error_page(StatusCode::INTERNAL_SERVER_ERROR, "Try again later.");
        }
    };
    if !client.redirects.contains(&redirect) {
        return error_page(
            StatusCode::BAD_REQUEST,
            "The redirect address is not registered for this client.",
        );
    }
    let state = p.get("state").copied().unwrap_or("").to_string();
    let iss = base(&s);
    let fail = |code: &str| -> Response {
        Redirect::to(&with_params(
            &redirect,
            &[("error", code), ("state", &state), ("iss", &iss)],
        ))
        .into_response()
    };
    if p.get("response_type").copied() != Some("code") {
        return fail("unsupported_response_type");
    }
    let challenge = p.get("code_challenge").copied().unwrap_or("");
    if p.get("code_challenge_method").copied() != Some("S256")
        || !challenge_shape(challenge)
        || state.len() > 512
    {
        return fail("invalid_request");
    }
    if p.get("resource").copied() != Some(resource(&s).as_str()) {
        return fail("invalid_target");
    }
    let mut scopes = Vec::new();
    for name in p
        .get("scope")
        .copied()
        .unwrap_or("")
        .split_ascii_whitespace()
    {
        match Scope::parse(name) {
            Some(sc) if !scopes.contains(&sc) => scopes.push(sc),
            Some(_) => {}
            None if name == "offline_access" => {}
            None => return fail("invalid_scope"),
        }
    }
    if scopes.is_empty() {
        scopes = vec![Scope::MailSearch, Scope::MailRead];
    }
    // Who is asking: a full session binds the request now; else it binds at resume.
    let raw_sess = session::from_headers(&headers, &s.cfg.server.base_url).map(str::to_owned);
    let now = db::now_unix();
    let raw_req = tokens::new_raw("");
    let row = RequestRow {
        client_id: client.id.clone(),
        redirect_uri: redirect.clone(),
        scopes: tokens::scopes_str(&scopes),
        challenge: challenge.to_string(),
        state: state.clone(),
        resource: resource(&s),
        expires_at: now + REQUEST_SECS,
        session_hash: None,
    };
    let req_hash = tokens::hash(&raw_req);
    let cid = client.id.clone();
    let res =
        s.db.call(move |c| {
            let sess = match raw_sess {
                Some(raw) => session::lookup(c, &raw, now)?.filter(|cur| cur.scope == "full"),
                None => None,
            };
            if super::pause::is_paused(c)? {
                return Ok(None);
            }
            let tx = c.transaction()?;
            store::sweep(&tx, now)?;
            // One consent per press of "Connect": the window closes here.
            if !store::take_connect_window(&tx, &cid, now)? {
                return Ok(None);
            }
            let row = RequestRow {
                session_hash: sess.as_ref().map(|s| s.id_hash.clone()),
                ..row
            };
            store::insert_request(&tx, &req_hash, &row)?;
            super::audit::event(&tx, "", "authorize", &cid, now)?;
            tx.commit()?;
            Ok(Some(sess.is_some()))
        })
        .await;
    let signed_in = match res {
        Ok(Some(b)) => b,
        Ok(None) => {
            return error_page(
                StatusCode::FORBIDDEN,
                "This client is not waiting for a connection. Press Connect on the Agent access page, then start again in your agent within 10 minutes.",
            );
        }
        Err(e) => {
            tracing::warn!(error = %e, "authorize failed");
            return error_page(StatusCode::INTERNAL_SERVER_ERROR, "Try again later.");
        }
    };
    let to = if signed_in { "/oauth/resume" } else { "/login" };
    set_cookie(
        Redirect::to(to).into_response(),
        &req_cookie(&s.cfg.server.base_url, &raw_req, REQUEST_SECS),
    )
}

// ---------- consent ----------

struct ConsentModel<'a> {
    req_raw: &'a str,
    client_name: &'a str,
    redirect_host: &'a str,
    net: &'a str,
    requested: &'a [Scope],
    ticked: &'a [Scope],
    fresh: bool,
    has_passkey: bool,
}

fn scope_text(s: Scope) -> &'static str {
    match s {
        Scope::MailSearch => "Search mail and list views (sender, subject, short excerpt)",
        Scope::MailRead => "Read whole conversations (text only, links removed)",
        Scope::ContactsRead => "Look up contacts",
        Scope::CalendarRead => "Read calendar events (31 days at most)",
        Scope::DraftsWrite => "Write its own drafts (you send them)",
        Scope::SendRequest => "Ask you to send one of its drafts",
        Scope::OrganizeWrite => "Organize: labels, move, to do, mark read",
    }
}

fn consent_view(m: &ConsentModel) -> Markup {
    let body = html! {
        header.pane-head {
            div.pane-title {
                h1 { "Connect an agent" }
                p.muted { "An agent wants access to your mail." }
            }
        }
        section.sec-card data-section="consent" {
            div.sec-head { h2 { (m.client_name) } }
            p.agent-warn role="alert" { (icon("shield")) " Continue only if you started this in Claude yourself, now." }
            ul.sec-facts {
                li data-fact="redirect" { span.sec-lbl { "Returns to" } span.sec-val { code { (m.redirect_host) } } }
                li data-fact="net" { span.sec-lbl { "Network" } span.sec-val { (if m.net == "anthropic" { "Anthropic servers only" } else { "Any network" }) } }
            }
            @if !m.has_passkey {
                p.sec-flash.err data-need-passkey { "Add a passkey on the Security page first. Agents need one." }
            } @else if !m.fresh {
                div.sec-stepup data-stepup="locked" data-attn {
                    p { "Confirm with your passkey, then allow." }
                    button.btn.btn-primary type="button" data-auth="stepup" { (icon("key")) "Confirm with passkey" }
                }
            }
            form method="post" action="/oauth/consent" data-consent {
                input type="hidden" name="req" value=(m.req_raw);
                fieldset.agent-scopes {
                    legend { "Allow" }
                    @for s in m.requested {
                        label.agent-scope {
                            input type="checkbox" name="scope" value=(s.name()) checked[m.ticked.contains(s)];
                            span { (scope_text(*s)) } " " code.muted { (s.name()) }
                        }
                    }
                }
                fieldset.agent-life {
                    legend { "For" }
                    @for d in LIVES {
                        label { input type="radio" name="life" value=(d) checked[d == 7]; (if d == 1 { "1 day".to_string() } else { format!("{d} days") }) }
                    }
                }
                div.agent-actions {
                    // Deny first: it is the default (Enter) button.
                    button.btn.btn-primary type="submit" name="decision" value="deny" autofocus { "Deny" }
                    button.btn type="submit" name="decision" value="allow" disabled[!m.fresh || !m.has_passkey] { "Allow" }
                }
            }
        }
    };
    page("Connect an agent", body, true)
}

fn redirect_host(uri: &str) -> String {
    let rest = uri.split_once("://").map_or(uri, |(_, r)| r);
    rest.split(['/', '?', '#']).next().unwrap_or("").to_string()
}

/// `GET /oauth/resume` (session): the consent page for the pending request of this browser.
pub async fn resume(
    State(s): State<AppState>,
    Extension(cur): Extension<Current>,
    headers: HeaderMap,
) -> Response {
    let Some(raw) = req_from_headers(&headers, &s.cfg.server.base_url) else {
        return error_page(StatusCode::BAD_REQUEST, "No agent connection is waiting.");
    };
    let now = db::now_unix();
    let h = tokens::hash(&raw);
    let sess = cur.id_hash.clone();
    let res =
        s.db.call(move |c| {
            let Some(req) = store::get_request(c, &h, now)? else {
                return Ok(None);
            };
            if !store::bind_request(c, &h, &sess)? {
                return Ok(None);
            }
            let client = store::get_client(c, &req.client_id)?.filter(|c| !c.disabled);
            let Some(client) = client else {
                return Ok(None);
            };
            let prior = store::list_grants(c)?
                .into_iter()
                .find(|g| g.client_id.as_deref() == Some(client.id.as_str()) && g.live(now));
            let has_passkey = db_auth::passkey_count(c)? > 0;
            Ok(Some((req, client, prior, has_passkey)))
        })
        .await;
    let (req, client, prior, has_passkey) = match res {
        Ok(Some(v)) => v,
        Ok(None) => {
            // Drop the cookie, so `/` stops sending this browser here.
            return set_cookie(
                error_page(
                    StatusCode::BAD_REQUEST,
                    "This agent connection expired or belongs to another sign-in. Start again in your agent.",
                ),
                &req_cookie(&s.cfg.server.base_url, "", 0),
            );
        }
        Err(e) => {
            tracing::warn!(error = %e, "resume failed");
            return error_page(StatusCode::INTERNAL_SERVER_ERROR, "Try again later.");
        }
    };
    let requested = tokens::parse_scopes(&req.scopes);
    // New scopes start unticked; a first grant starts with the two read scopes.
    let base_set = match &prior {
        Some(g) => tokens::parse_scopes(&g.scopes),
        None => vec![Scope::MailSearch, Scope::MailRead],
    };
    let ticked: Vec<Scope> = requested
        .iter()
        .copied()
        .filter(|s| base_set.contains(s))
        .collect();
    let page = consent_view(&ConsentModel {
        req_raw: &raw,
        client_name: &client.name,
        redirect_host: &redirect_host(&req.redirect_uri),
        net: &client.net,
        requested: &requested,
        ticked: &ticked,
        fresh: stepup_fresh(&cur, now),
        has_passkey,
    });
    with_form_target(page.into_response(), &req.redirect_uri)
}

/// The consent answer is a 303 to the registered redirect URI. Browsers check the page's
/// `form-action` on that redirect, so this page allows `'self'` plus exactly that origin
/// (owner-registered, exact match; no wildcard). Other directives stay the global CSP.
fn with_form_target(mut res: Response, redirect_uri: &str) -> Response {
    let Some(origin) = origin_of(redirect_uri) else {
        return res;
    };
    let csp = crate::web::headers::CSP.replace(
        "form-action 'self'",
        &format!("form-action 'self' {origin}"),
    );
    if let Ok(v) = axum::http::HeaderValue::from_str(&csp) {
        res.headers_mut().insert(header::CONTENT_SECURITY_POLICY, v);
    }
    res
}

/// `scheme://host[:port]` of an absolute http(s) URI; `None` for anything a CSP source
/// could misread (spaces, quotes, semicolons, commas, userinfo).
fn origin_of(uri: &str) -> Option<String> {
    let (scheme, rest) = uri.split_once("://")?;
    if scheme != "https" && scheme != "http" {
        return None;
    }
    let host = rest.split(['/', '?', '#']).next()?;
    let bad = |c: char| c.is_whitespace() || matches!(c, ';' | ',' | '\'' | '"' | '@');
    if host.is_empty() || host.chars().any(bad) {
        return None;
    }
    Some(format!("{scheme}://{host}"))
}

/// `POST /oauth/consent` (session, `guard`): allow (passkey step-up <= 120 s) or deny.
pub async fn consent(
    State(s): State<AppState>,
    Extension(cur): Extension<Current>,
    body: Bytes,
) -> Response {
    let pairs = std::str::from_utf8(&body).ok().and_then(parse_form);
    let Some(pairs) = pairs else {
        return error_page(StatusCode::BAD_REQUEST, "The form is malformed.");
    };
    let mut req_raw = None;
    let mut decision = None;
    let mut life = None;
    let mut ticked: Vec<String> = Vec::new();
    for (k, v) in &pairs {
        let dup = match k.as_str() {
            "req" => req_raw.replace(v.clone()).is_some(),
            "decision" => decision.replace(v.clone()).is_some(),
            "life" => life.replace(v.clone()).is_some(),
            "scope" => {
                ticked.push(v.clone());
                false
            }
            _ => false,
        };
        if dup {
            return error_page(StatusCode::BAD_REQUEST, "The form is malformed.");
        }
    }
    let Some(req_raw) = req_raw else {
        return error_page(StatusCode::BAD_REQUEST, "No agent connection is waiting.");
    };
    let allow = match decision.as_deref() {
        Some("allow") => true,
        Some("deny") => false,
        _ => return error_page(StatusCode::BAD_REQUEST, "Choose Allow or Deny."),
    };
    let now = db::now_unix();
    let fresh = stepup_fresh(&cur, now);
    let h = tokens::hash(&req_raw);
    let sess = cur.id_hash.clone();
    let out =
        s.db.call(move |c| -> db::DbResult<Result<Outcome, &'static str>> {
            let tx = c.transaction()?;
            let Some(req) = store::get_request(&tx, &h, now)? else {
                return Ok(Err("expired"));
            };
            if req.session_hash.as_deref() != Some(sess.as_str()) {
                return Ok(Err("expired"));
            }
            if !allow {
                store::take_request(&tx, &h, now)?;
                super::audit::event(&tx, "", "consent_deny", &req.client_id, now)?;
                tx.commit()?;
                return Ok(Ok(Outcome::Denied(req)));
            }
            if db_auth::passkey_count(&tx)? == 0 {
                return Ok(Err("passkey"));
            }
            if !fresh {
                return Ok(Err("stepup"));
            }
            let requested = tokens::parse_scopes(&req.scopes);
            let mut scopes: Vec<Scope> = Vec::new();
            for t in &ticked {
                match Scope::parse(t) {
                    Some(sc) if requested.contains(&sc) => {
                        if !scopes.contains(&sc) {
                            scopes.push(sc);
                        }
                    }
                    _ => return Ok(Err("scope")),
                }
            }
            if scopes.is_empty() {
                return Ok(Err("noscope"));
            }
            let days = match life.as_deref().map(str::parse::<i64>) {
                Some(Ok(d)) if LIVES.contains(&d) => d,
                None => 7,
                _ => return Ok(Err("life")),
            };
            let Some(client) = store::get_client(&tx, &req.client_id)?.filter(|c| !c.disabled)
            else {
                return Ok(Err("expired"));
            };
            store::take_request(&tx, &h, now)?;
            // A client has at most one live grant: a new consent replaces it.
            store::revoke_client_grants(&tx, &client.id, now)?;
            let grant = GrantRow {
                id: tokens::new_id(),
                client_id: Some(client.id.clone()),
                personal: false,
                name: client.name.clone(),
                scopes: tokens::scopes_str(&scopes),
                net: client.net.clone(),
                created_at: now,
                expires_at: now + days * 86_400,
                last_used_at: None,
                revoked_at: None,
                suspended_at: None,
            };
            store::insert_grant(&tx, &grant)?;
            let code = tokens::new_raw("");
            store::insert_code(
                &tx,
                &tokens::hash(&code),
                &CodeRow {
                    grant_id: grant.id.clone(),
                    client_id: client.id.clone(),
                    redirect_uri: req.redirect_uri.clone(),
                    challenge: req.challenge.clone(),
                    resource: req.resource.clone(),
                    expires_at: now + tokens::CODE_SECS,
                    used_at: None,
                },
            )?;
            super::audit::event(&tx, &grant.id, "consent", &grant.scopes, now)?;
            tx.commit()?;
            Ok(Ok(Outcome::Allowed {
                req,
                code,
                grant: Box::new(grant),
            }))
        })
        .await;
    let iss = base(&s);
    let clear = req_cookie(&s.cfg.server.base_url, "", 0);
    match out {
        Ok(Ok(Outcome::Denied(req))) => set_cookie(
            Redirect::to(&with_params(
                &req.redirect_uri,
                &[
                    ("error", "access_denied"),
                    ("state", &req.state),
                    ("iss", &iss),
                ],
            ))
            .into_response(),
            &clear,
        ),
        Ok(Ok(Outcome::Allowed { req, code, grant })) => {
            crate::web::notify_routes::agent_pending(
                &s,
                "Agent connected",
                &format!("{} can now use: {}", grant.name, grant.scopes),
            )
            .await;
            set_cookie(
                Redirect::to(&with_params(
                    &req.redirect_uri,
                    &[("code", &code), ("state", &req.state), ("iss", &iss)],
                ))
                .into_response(),
                &clear,
            )
        }
        Ok(Err(why)) => error_page(
            StatusCode::FORBIDDEN,
            match why {
                "stepup" => "Confirm with your passkey (within the last 2 minutes), then allow.",
                "passkey" => "Add a passkey first: agents need one.",
                "scope" => "A ticked permission was not requested.",
                "noscope" => "Tick at least one permission.",
                "life" => "Choose 1, 7 or 30 days.",
                _ => {
                    "This agent connection expired or belongs to another sign-in. Start again in your agent."
                }
            },
        ),
        Err(e) => {
            tracing::warn!(error = %e, "consent failed");
            error_page(StatusCode::INTERNAL_SERVER_ERROR, "Try again later.")
        }
    }
}

enum Outcome {
    Denied(RequestRow),
    Allowed {
        req: RequestRow,
        code: String,
        grant: Box<GrantRow>,
    },
}

// ---------- token endpoint ----------

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn token_json(status: StatusCode, body: serde_json::Value) -> Response {
    let mut res = (status, Json(body)).into_response();
    let h = res.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(header::PRAGMA, HeaderValue::from_static("no-cache"));
    res
}

fn token_err(status: StatusCode, code: &str) -> Response {
    token_json(status, json!({ "error": code }))
}

/// Per-client token-endpoint gate key (1 request per second, `auth_kv`).
pub fn gate_key(client_id: &str) -> String {
    format!("agent_token:{client_id}")
}

/// `POST /oauth/token`: form-encoded, `client_secret_post`, codes and refresh tokens.
pub async fn token(
    State(s): State<AppState>,
    proxy_ip: Option<Extension<crate::web::proxy_sig::ProxyIp>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let form = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| {
            v.split(';').next().is_some_and(|m| {
                m.trim()
                    .eq_ignore_ascii_case("application/x-www-form-urlencoded")
            })
        });
    if !form || headers.contains_key(header::AUTHORIZATION) {
        return token_err(StatusCode::BAD_REQUEST, "invalid_request");
    }
    let pairs = std::str::from_utf8(&body).ok().and_then(parse_form);
    let Some(pairs) = pairs else {
        return token_err(StatusCode::BAD_REQUEST, "invalid_request");
    };
    let Some(p) = single(&pairs) else {
        return token_err(StatusCode::BAD_REQUEST, "invalid_request");
    };
    let get = |k: &str| p.get(k).map(|v| v.to_string());
    let client_id = get("client_id").unwrap_or_default();
    let secret = get("client_secret").unwrap_or_default();
    let grant_type = get("grant_type").unwrap_or_default();
    let code = get("code");
    let redirect = get("redirect_uri").unwrap_or_default();
    let verifier = get("code_verifier").unwrap_or_default();
    let refresh = get("refresh_token");
    let res_param = get("resource");
    let scope = get("scope");
    if res_param.as_deref().is_some_and(|r| r != resource(&s)) {
        return token_err(StatusCode::BAD_REQUEST, "invalid_target");
    }
    let scope_req: Option<Vec<Scope>> = match scope.as_deref() {
        None => None,
        Some(sc) => {
            let mut v = Vec::new();
            for n in sc.split_ascii_whitespace() {
                match Scope::parse(n) {
                    Some(x) if !v.contains(&x) => v.push(x),
                    Some(_) => {}
                    None if n == "offline_access" => {}
                    None => return token_err(StatusCode::BAD_REQUEST, "invalid_scope"),
                }
            }
            Some(v)
        }
    };
    let ip = proxy_ip.and_then(|Extension(p)| p.0);
    let cidrs = s.cfg.agent.anthropic_cidrs.clone();
    let now = db::now_unix();
    let now_ms = now_ms();
    let out =
        s.db.call(move |c| -> db::DbResult<Result<tokens::Pair, TokenFail>> {
            let Some(client) = store::get_client(c, &client_id)?.filter(|c| !c.disabled) else {
                return Ok(Err(TokenFail::Client));
            };
            // Secret first (256-bit, constant time): only the holder of the secret can spend the
            // per-client 1/s slot, so knowing the public client id cannot hold the gate shut.
            if !clients::secret_ok(&client, &secret) {
                return Ok(Err(TokenFail::Client));
            }
            if !db_auth::attempt_gate(c, &gate_key(&client.id), now_ms)? {
                return Ok(Err(TokenFail::Slow));
            }
            if super::pause::is_paused(c)? {
                return Ok(Err(TokenFail::Paused));
            }
            // Same network rule as a bearer call (the client's class; grants copy it).
            if !super::net::allowed(&client.net, ip, &cidrs) {
                return Ok(Err(TokenFail::Client));
            }
            let tx = c.transaction()?;
            store::sweep(&tx, now)?;
            let r = match (grant_type.as_str(), code, refresh) {
                ("authorization_code", Some(code), None) if scope_req.is_none() => {
                    tokens::exchange_code(
                        &tx,
                        &client.id,
                        &code,
                        &verifier,
                        &redirect,
                        res_param.as_deref(),
                        now,
                    )?
                }
                ("refresh_token", None, Some(rt)) => {
                    tokens::refresh(&tx, &client.id, &rt, scope_req.as_deref(), now)?
                }
                ("authorization_code" | "refresh_token", _, _) => {
                    return Ok(Err(TokenFail::Request));
                }
                _ => return Ok(Err(TokenFail::GrantType)),
            };
            let (grant, event, result) = match &r {
                Ok(p) => (
                    p.grant_id.as_str(),
                    if grant_type == "refresh_token" {
                        "refresh"
                    } else {
                        "token"
                    },
                    "ok",
                ),
                Err(Refused::Reuse { grant_id }) => (grant_id.as_str(), "token_reuse", "revoked"),
                Err(_) => ("", "token_refused", grant_type.as_str()),
            };
            super::audit::write(
                &tx,
                &super::contract::AuditRow {
                    grant,
                    ip,
                    event,
                    args: &client.id,
                    result,
                    items: 0,
                    bytes: 0,
                },
                now,
            )?;
            tx.commit()?;
            Ok(r.map_err(TokenFail::Refused))
        })
        .await;
    match out {
        Ok(Ok(p)) => token_json(
            StatusCode::OK,
            json!({
                "access_token": p.access,
                "token_type": "Bearer",
                "expires_in": p.expires_in,
                "refresh_token": p.refresh,
                "scope": tokens::scopes_str(&p.scopes),
            }),
        ),
        Ok(Err(TokenFail::Paused)) => {
            token_err(StatusCode::SERVICE_UNAVAILABLE, "temporarily_unavailable")
        }
        Ok(Err(TokenFail::Client)) => token_err(StatusCode::UNAUTHORIZED, "invalid_client"),
        Ok(Err(TokenFail::Slow)) => {
            let mut r = token_err(StatusCode::TOO_MANY_REQUESTS, "slow_down");
            r.headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from_static("1"));
            r
        }
        Ok(Err(TokenFail::Request)) => token_err(StatusCode::BAD_REQUEST, "invalid_request"),
        Ok(Err(TokenFail::GrantType)) => {
            token_err(StatusCode::BAD_REQUEST, "unsupported_grant_type")
        }
        Ok(Err(TokenFail::Refused(Refused::InvalidScope))) => {
            token_err(StatusCode::BAD_REQUEST, "invalid_scope")
        }
        Ok(Err(TokenFail::Refused(Refused::Reuse { .. }))) => {
            crate::web::notify_routes::agent_pending(
                &s,
                "Agent access revoked",
                "A used token came back (possible theft). The grant is revoked; reconnect if this was you.",
            )
            .await;
            token_err(StatusCode::BAD_REQUEST, "invalid_grant")
        }
        Ok(Err(TokenFail::Refused(Refused::InvalidGrant))) => {
            token_err(StatusCode::BAD_REQUEST, "invalid_grant")
        }
        Err(e) => {
            tracing::warn!(error = %e, "token endpoint failed");
            token_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error")
        }
    }
}

enum TokenFail {
    Paused,
    Client,
    Slow,
    Request,
    GrantType,
    Refused(Refused),
}

/// `/oauth/authorize`: web stack without `require_auth` (mounted by `web::router` when agents
/// are enabled).
pub fn open_routes() -> Router<AppState> {
    Router::new().route("/oauth/authorize", get(authorize))
}

/// `/oauth/resume`, `/oauth/consent`: behind `require_auth`.
pub fn session_routes() -> Router<AppState> {
    Router::new().route("/oauth/resume", get(resume)).route(
        "/oauth/consent",
        post(consent).layer(tower_http::limit::RequestBodyLimitLayer::new(16 * 1024)),
    )
}

/// Unique non-empty set check helper for tests of the scope list.
pub fn distinct(v: &[Scope]) -> bool {
    v.iter().collect::<HashSet<_>>().len() == v.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn form_codec() {
        assert_eq!(
            parse_form("a=1&b=x+y&c=%2F%3D&d").unwrap(),
            vec![
                ("a".into(), "1".into()),
                ("b".into(), "x y".into()),
                ("c".into(), "/=".into()),
                ("d".into(), "".into())
            ]
        );
        assert!(parse_form("a=%zz").is_none());
        assert!(parse_form("a=%ff").is_none(), "not UTF-8");
        assert!(single(&parse_form("a=1&a=2").unwrap()).is_none());
        assert_eq!(pct_encode("a b/&"), "a%20b%2F%26");
        assert_eq!(
            with_params(
                "https://x/cb",
                &[("code", "c"), ("state", ""), ("iss", "https://m")]
            ),
            "https://x/cb?code=c&iss=https%3A%2F%2Fm"
        );
    }

    #[test]
    fn fresh_stepup_is_120_s() {
        let cur = |until| Current {
            id_hash: String::new(),
            scope: "full".into(),
            stepup_until: until,
            created: 0,
        };
        let now = 10_000;
        assert!(stepup_fresh(&cur(now + 600), now));
        assert!(stepup_fresh(&cur(now + 480), now));
        assert!(!stepup_fresh(&cur(now + 479), now), "121 s old");
        assert!(!stepup_fresh(&cur(0), now));
    }
}
