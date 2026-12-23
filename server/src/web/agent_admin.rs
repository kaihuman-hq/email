//! `/security/agents` (agent API WP-A, r2 D12): owner admin page for agent clients, grants,
//! personal tokens, the kill switches and the audit log. Plain forms; every change answers 303
//! back to the page with `?ok=` / `?err=`. The two answers that carry a secret (a new client,
//! a personal token) are 200 pages, never a redirect, so a secret never sits in a URL.

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Extension, Path, Query, State};
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use rusqlite::Connection;
use serde::Deserialize;
use tower_http::limit::RequestBodyLimitLayer;

use super::AppState;
use super::agent_admin_templates::{self as t, Reveal, Stepup};
use super::security_routes::utc;
use super::session::Current;
use crate::agent::contract::Scope;
use crate::agent::{audit, clients, net, oauth, pause, tokens};
use crate::db::agent_auth as store;
use crate::db::{self, DbResult, auth as db_auth};

const MAX_CLIENTS: usize = 20;
const LOG_ROWS: i64 = 200;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/security/agents", get(page))
        .route("/security/agents/clients", post(create_client))
        .route("/security/agents/clients/{id}/connect", post(connect))
        .route("/security/agents/clients/{id}/disable", post(disable))
        .route("/security/agents/grants/{id}/revoke", post(revoke))
        .route("/security/agents/grants/{id}/resume", post(resume))
        .route("/security/agents/pause", post(pause_on))
        .route("/security/agents/unpause", post(pause_off))
        .route("/security/agents/revoke-all", post(revoke_all))
        .route("/security/agents/personal", post(personal))
        .layer(RequestBodyLimitLayer::new(16 * 1024))
}

fn to(kind: &str, code: &str) -> Response {
    Redirect::to(&format!("/security/agents?{kind}={code}")).into_response()
}

fn internal(what: &str, e: impl std::fmt::Display) -> Response {
    tracing::warn!(error = %e, "agent admin: {what} failed");
    to("err", "internal")
}

fn stepup_open(cur: &Current, now: i64) -> bool {
    cur.stepup_until > now
}

#[derive(Deserialize)]
struct Q {
    ok: Option<String>,
    err: Option<String>,
    grant: Option<String>,
    event: Option<String>,
    day: Option<String>,
}

/// `[from, to)` of a `YYYY-MM-DD` UTC day; None for anything that is not a real date.
fn day_range(s: &str) -> Option<(i64, i64)> {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let num = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, m, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Days from civil (Hinnant).
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let from = (era * 146_097 + doe - 719_468) * 86_400;
    // 2023-02-31 rolls over: only a date that formats back to itself counts.
    (utc(from).get(..10) == Some(s)).then_some((from, from + 86_400))
}

fn short(s: Option<String>) -> String {
    s.unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .take(64)
        .collect()
}

struct Data {
    paused: bool,
    has_passkey: bool,
    clients: Vec<store::ClientRow>,
    grants: Vec<store::GrantRow>,
    /// Addresses each grant was used from (newest first, at most 5).
    ips: std::collections::HashMap<String, Vec<String>>,
    log: Vec<audit::Entry>,
    events: Vec<String>,
}

fn load(c: &Connection, f: &audit::Filter) -> DbResult<Data> {
    Ok(Data {
        paused: pause::is_paused(c)?,
        has_passkey: db_auth::passkey_count(c)? > 0,
        clients: store::list_clients(c)?,
        ips: {
            let mut m = std::collections::HashMap::new();
            for g in store::list_grants(c)? {
                m.insert(g.id.clone(), store::grant_ips(c, &g.id, 5)?);
            }
            m
        },
        grants: store::list_grants(c)?,
        log: audit::list(c, f, LOG_ROWS)?,
        events: audit::events(c)?,
    })
}

async fn render(s: &AppState, cur: &Current, q: Q, reveal: Option<Reveal>) -> Response {
    let now = db::now_unix();
    let (grant, event, day) = (
        short(q.grant.clone()),
        short(q.event.clone()),
        short(q.day.clone()),
    );
    let filter = audit::Filter {
        grant: (!grant.is_empty()).then(|| grant.clone()),
        event: (!event.is_empty()).then(|| event.clone()),
        day: day_range(&day),
    };
    let d = match s.db.call(move |c| load(c, &filter)).await {
        Ok(d) => d,
        Err(e) => return internal("load", e),
    };
    let stepup = if stepup_open(cur, now) {
        Stepup::Open
    } else if d.has_passkey {
        Stepup::Locked
    } else {
        Stepup::Fresh
    };
    let model = t::Model {
        enabled: s.cfg.agent.enabled,
        paused: d.paused,
        clients: &d.clients,
        grants: &d.grants,
        ips: &d.ips,
        log: &d.log,
        events: &d.events,
        filter_grant: &grant,
        filter_event: &event,
        filter_day: if day_range(&day).is_some() { &day } else { "" },
        stepup,
        fresh: oauth::stepup_fresh(cur, now),
        stepup_until: cur.stepup_until,
        now,
        flash: t::message(q.ok.as_deref(), q.err.as_deref()),
        flash_stepup: q.err.as_deref() == Some("stepup"),
        reveal: reveal.as_ref(),
    };
    let mut res = t::view(&model).into_response();
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

async fn page(
    State(s): State<AppState>,
    Extension(cur): Extension<Current>,
    Query(q): Query<Q>,
) -> Response {
    render(&s, &cur, q, None).await
}

fn no_query() -> Q {
    Q {
        ok: None,
        err: None,
        grant: None,
        event: None,
        day: None,
    }
}

fn first<'a>(f: &'a [(String, String)], k: &str) -> Option<&'a str> {
    f.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str())
}

fn all<'a>(f: &'a [(String, String)], k: &'a str) -> impl Iterator<Item = &'a str> {
    f.iter()
        .filter(move |(n, _)| n == k)
        .map(|(_, v)| v.as_str())
}

fn clean_name(s: &str) -> String {
    s.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(64)
        .collect()
}

/// `POST /security/agents/clients`: step-up. Answers the page with the secret, once.
async fn create_client(
    State(s): State<AppState>,
    Extension(cur): Extension<Current>,
    body: Bytes,
) -> Response {
    let now = db::now_unix();
    if !stepup_open(&cur, now) {
        return to("err", "stepup");
    }
    let Some(form) = std::str::from_utf8(&body).ok().and_then(oauth::parse_form) else {
        return to("err", "form");
    };
    let name = clean_name(first(&form, "name").unwrap_or(""));
    if name.is_empty() {
        return to("err", "name");
    }
    let net_class = first(&form, "net").unwrap_or("");
    if !matches!(net_class, net::ANY | net::ANTHROPIC) {
        return to("err", "net");
    }
    let mut redirects: Vec<String> = Vec::new();
    if first(&form, "claude_ai").is_some_and(|v| !v.is_empty()) {
        redirects.push(clients::CLAUDE_AI.into());
    }
    if first(&form, "claude_com").is_some_and(|v| !v.is_empty()) {
        redirects.push(clients::CLAUDE_COM.into());
    }
    let port = first(&form, "port").map(str::trim).unwrap_or("");
    if !port.is_empty() {
        let Ok(p) = port.parse::<u16>() else {
            return to("err", "redirect");
        };
        redirects.push(clients::localhost(p));
    }
    if redirects.is_empty() || !redirects.iter().all(|r| clients::redirect_allowed(r)) {
        return to("err", "redirect");
    }
    let net_class = net_class.to_string();
    let res =
        s.db.call(move |c| {
            if store::list_clients(c)?.len() >= MAX_CLIENTS {
                return Ok(None);
            }
            let tx = c.transaction()?;
            let (row, secret) = clients::create(&tx, &name, &redirects, &net_class, now)?;
            audit::event(&tx, "", "client_create", &row.id, now)?;
            tx.commit()?;
            Ok(Some((row, secret)))
        })
        .await;
    match res {
        Ok(Some((row, secret))) => {
            tracing::info!("agent client created");
            render(
                &s,
                &cur,
                no_query(),
                Some(Reveal::Client {
                    id: row.id,
                    name: row.name,
                    secret,
                }),
            )
            .await
        }
        Ok(None) => to("err", "limit"),
        Err(e) => internal("client create", e),
    }
}

/// `POST /security/agents/clients/{id}/connect`: step-up; opens the pairing window.
async fn connect(
    State(s): State<AppState>,
    Extension(cur): Extension<Current>,
    Path(id): Path<String>,
) -> Response {
    let now = db::now_unix();
    if !stepup_open(&cur, now) {
        return to("err", "stepup");
    }
    let res =
        s.db.call(move |c| {
            let tx = c.transaction()?;
            let ok = store::set_connect_until(&tx, &id, now + clients::WINDOW_SECS)?;
            if ok {
                audit::event(&tx, "", "client_connect", &id, now)?;
            }
            tx.commit()?;
            Ok(ok)
        })
        .await;
    match res {
        Ok(true) => to("ok", "connect"),
        Ok(false) => to("err", "notfound"),
        Err(e) => internal("connect", e),
    }
}

/// `POST /security/agents/clients/{id}/disable`: no step-up (it only removes access).
async fn disable(State(s): State<AppState>, Path(id): Path<String>) -> Response {
    let now = db::now_unix();
    let res =
        s.db.call(move |c| {
            let tx = c.transaction()?;
            let ok = store::disable_client(&tx, &id)?;
            let n = store::revoke_client_grants(&tx, &id, now)?.len();
            if ok {
                audit::event(
                    &tx,
                    "",
                    "client_disable",
                    &format!("{id}: {n} grants revoked"),
                    now,
                )?;
            }
            tx.commit()?;
            Ok(ok)
        })
        .await;
    match res {
        Ok(true) => to("ok", "disabled"),
        Ok(false) => to("err", "notfound"),
        Err(e) => internal("disable", e),
    }
}

/// `POST /security/agents/grants/{id}/revoke`: no step-up.
async fn revoke(State(s): State<AppState>, Path(id): Path<String>) -> Response {
    let now = db::now_unix();
    let res =
        s.db.call(move |c| {
            let tx = c.transaction()?;
            let ok = store::revoke_grant(&tx, &id, now)?;
            if ok {
                audit::event(&tx, &id, "grant_revoke", "ok", now)?;
            }
            tx.commit()?;
            Ok(ok)
        })
        .await;
    match res {
        Ok(true) => to("ok", "revoked"),
        Ok(false) => to("err", "notfound"),
        Err(e) => internal("revoke", e),
    }
}

/// `POST /security/agents/grants/{id}/resume`: step-up.
async fn resume(
    State(s): State<AppState>,
    Extension(cur): Extension<Current>,
    Path(id): Path<String>,
) -> Response {
    let now = db::now_unix();
    if !stepup_open(&cur, now) {
        return to("err", "stepup");
    }
    let res =
        s.db.call(move |c| {
            let tx = c.transaction()?;
            let ok = store::resume_grant(&tx, &id)?;
            if ok {
                audit::event(&tx, &id, "grant_resume", "ok", now)?;
            }
            tx.commit()?;
            Ok(ok)
        })
        .await;
    match res {
        Ok(true) => to("ok", "resumed"),
        Ok(false) => to("err", "notfound"),
        Err(e) => internal("resume", e),
    }
}

async fn set_pause(s: &AppState, on: bool) -> Response {
    let now = db::now_unix();
    let res =
        s.db.call(move |c| {
            let tx = c.transaction()?;
            pause::set_paused(&tx, on)?;
            audit::event(&tx, "", if on { "pause" } else { "unpause" }, "ok", now)?;
            tx.commit()?;
            Ok(())
        })
        .await;
    match res {
        Ok(()) => to("ok", if on { "pause" } else { "unpause" }),
        Err(e) => internal("pause", e),
    }
}

/// `POST /security/agents/pause`: no step-up (turning agents off is always allowed).
async fn pause_on(State(s): State<AppState>) -> Response {
    set_pause(&s, true).await
}

/// `POST /security/agents/unpause`: step-up.
async fn pause_off(State(s): State<AppState>, Extension(cur): Extension<Current>) -> Response {
    if !stepup_open(&cur, db::now_unix()) {
        return to("err", "stepup");
    }
    set_pause(&s, false).await
}

/// `POST /security/agents/revoke-all`: no step-up.
async fn revoke_all(State(s): State<AppState>) -> Response {
    let now = db::now_unix();
    let res =
        s.db.call(move |c| {
            let tx = c.transaction()?;
            let n = store::revoke_all(&tx, now)?;
            audit::event(&tx, "", "revoke_all", &format!("{n} grants"), now)?;
            tx.commit()?;
            Ok(n)
        })
        .await;
    match res {
        Ok(_) => to("ok", "revoked_all"),
        Err(e) => internal("revoke-all", e),
    }
}

/// `POST /security/agents/personal`: a passkey must exist and its confirmation be fresh
/// (<= 2 min). Answers the page with the raw token, once.
async fn personal(
    State(s): State<AppState>,
    Extension(cur): Extension<Current>,
    body: Bytes,
) -> Response {
    let now = db::now_unix();
    match s.db.call(|c| db_auth::passkey_count(c)).await {
        Ok(0) => return to("err", "passkey"),
        Ok(_) => {}
        Err(e) => return internal("passkey count", e),
    }
    if !oauth::stepup_fresh(&cur, now) {
        return to("err", "stepup");
    }
    let Some(form) = std::str::from_utf8(&body).ok().and_then(oauth::parse_form) else {
        return to("err", "form");
    };
    let name = clean_name(first(&form, "name").unwrap_or(""));
    let Ok(days) = first(&form, "days").unwrap_or("").trim().parse::<i64>() else {
        return to("err", "life");
    };
    // Network: Anthropic's published ranges, or the owner's own addresses (never "any").
    let net_class = match first(&form, "net").unwrap_or("") {
        net::ANTHROPIC => net::ANTHROPIC.to_string(),
        "addresses" => match net::parse_list(first(&form, "addresses").unwrap_or("")) {
            Ok(list) => list,
            Err(_) => return to("err", "addrs"),
        },
        _ => return to("err", "net"),
    };
    let mut scopes: Vec<Scope> = Vec::new();
    for v in all(&form, "scope") {
        let Some(sc) = Scope::parse(v) else {
            return to("err", "scope");
        };
        if !scopes.contains(&sc) {
            scopes.push(sc);
        }
    }
    let res =
        s.db.call(move |c| {
            let tx = c.transaction()?;
            match tokens::create_personal(&tx, &name, &scopes, &net_class, days, now)? {
                Ok((id, raw)) => {
                    audit::event(&tx, &id, "personal_token", "ok", now)?;
                    tx.commit()?;
                    Ok(Ok((name, raw)))
                }
                Err(code) => Ok(Err(code)),
            }
        })
        .await;
    match res {
        Ok(Ok((name, raw))) => {
            tracing::info!("personal agent token created");
            render(&s, &cur, no_query(), Some(Reveal::Token { name, raw })).await
        }
        Ok(Err(code)) => to("err", code),
        Err(e) => internal("personal token", e),
    }
}
