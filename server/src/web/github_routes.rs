//! Export to a GitHub repository (docs/kaihuman-integration.md): status, repo / branch
//! pickers, the commit itself and the kaihuman sign-in hand-over. JSON in and out; the
//! token stays on the server.

use std::collections::HashSet;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Json, Router};
use serde::Deserialize;
use serde_json::json;

use super::AppState;
use super::export_routes::{MAX_THREADS, parse_ids};
use crate::db::threads;
use crate::export::markdown::{file_name, thread_markdown};
use crate::github::{self, Committed, GithubError, Session, Source};

/// Most files (= commits) of one "one file per conversation" export.
pub const MAX_FILES: usize = 50;
const STATE_COOKIE: &str = "gh_oauth_state";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/github/status", get(status))
        .route("/github/repos", get(repos))
        .route("/github/branches", get(branches))
        .route("/github/login", get(login))
        .route("/github/callback", get(callback_get).post(callback_post))
        .route("/github/logout", post(logout))
        .route("/export/github", post(export))
}

fn fail(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(json!({ "error": msg.into() }))).into_response()
}

fn gh_fail(e: GithubError, src: Source) -> Response {
    let status = match e {
        GithubError::Unauthorized => {
            if src == Source::Kaihuman {
                github::clear_session();
            }
            StatusCode::FORBIDDEN
        }
        GithubError::Invalid(_) => StatusCode::BAD_REQUEST,
        GithubError::Api(_) | GithubError::Http(_) => StatusCode::BAD_GATEWAY,
    };
    fail(status, e.to_string())
}

fn not_connected() -> Response {
    fail(StatusCode::CONFLICT, "GitHub is not connected")
}

/// Cross-origin POSTs are refused: `SameSite=Lax` alone lets sibling `*.kaihuman.com`
/// sites post with the session cookie. Browsers send `Origin` on every POST.
fn same_origin(s: &AppState, headers: &HeaderMap) -> bool {
    let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) else {
        return true;
    };
    let base = s.cfg.server.base_url.trim_end_matches('/');
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    origin == base
        || origin
            .split_once("://")
            .is_some_and(|(_, h)| !host.is_empty() && h == host)
}

fn secure(s: &AppState) -> &'static str {
    if s.cfg.server.base_url.starts_with("https") {
        "; Secure"
    } else {
        ""
    }
}

fn state_cookie(s: &AppState, value: &str, max_age: u32) -> Option<HeaderValue> {
    HeaderValue::from_str(&format!(
        "{STATE_COOKIE}={value}; HttpOnly; SameSite=Lax; Path=/github; Max-Age={max_age}{}",
        secure(s)
    ))
    .ok()
}

fn read_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    raw.split(';')
        .filter_map(|p| p.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.to_string())
}

/// `GET /github/status`: what the export dialog needs before it asks GitHub anything.
async fn status(State(s): State<AppState>) -> Response {
    let cfg = &s.cfg.github;
    let can_sign_in = !cfg.login_url.is_empty();
    let mut connected = None;
    if let Some((client, src)) = github::client(cfg).await {
        match client.login().await {
            Ok(login) => connected = Some((login, src)),
            Err(GithubError::Unauthorized) if src == Source::Kaihuman => github::clear_session(),
            Err(e) => tracing::warn!(error = %e, "github status"),
        }
    }
    Json(json!({
        "connected": connected.is_some(),
        "login": connected.as_ref().map(|c| c.0.clone()),
        "source": connected.as_ref().map(|c| c.1),
        "can_sign_in": can_sign_in,
        "repo": cfg.repo,
        "branch": cfg.branch,
        "path": cfg.path,
        "max_files": MAX_FILES,
    }))
    .into_response()
}

/// `GET /github/repos`: `[{full_name, default_branch}]`.
async fn repos(State(s): State<AppState>) -> Response {
    let Some((client, src)) = github::client(&s.cfg.github).await else {
        return not_connected();
    };
    match client.repos().await {
        Ok(list) => Json(list).into_response(),
        Err(e) => gh_fail(e, src),
    }
}

#[derive(Deserialize)]
struct RepoQuery {
    repo: String,
}

/// `GET /github/branches?repo=owner/name`: `["main", …]`.
async fn branches(State(s): State<AppState>, Query(q): Query<RepoQuery>) -> Response {
    let Some((client, src)) = github::client(&s.cfg.github).await else {
        return not_connected();
    };
    match client.branches(&q.repo).await {
        Ok(list) => Json(list).into_response(),
        Err(e) => gh_fail(e, src),
    }
}

/// `GET /github/login`: start the kaihuman GitHub sign-in. The random `state` is kept in
/// an HttpOnly cookie and must come back on the callback (no login CSRF: nobody else can
/// attach their GitHub account to this mailbox).
async fn login(State(s): State<AppState>) -> Response {
    let url = &s.cfg.github.login_url;
    if url.is_empty() {
        return fail(StatusCode::NOT_FOUND, "GitHub sign-in is not configured");
    }
    let state = uuid::Uuid::new_v4().simple().to_string();
    let sep = if url.contains('?') { '&' } else { '?' };
    let mut res = Redirect::to(&format!("{url}{sep}state={state}")).into_response();
    if let Some(c) = state_cookie(&s, &state, 600) {
        res.headers_mut().insert(header::SET_COOKIE, c);
    }
    res
}

#[derive(Deserialize)]
struct Callback {
    #[serde(default)]
    state: String,
    #[serde(default)]
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    /// Seconds, as text (form / query values are strings).
    #[serde(default)]
    expires_in: Option<String>,
}

async fn callback_get(
    State(s): State<AppState>,
    headers: HeaderMap,
    Query(c): Query<Callback>,
) -> Response {
    callback(&s, &headers, c)
}

async fn callback_post(
    State(s): State<AppState>,
    headers: HeaderMap,
    Form(c): Form<Callback>,
) -> Response {
    callback(&s, &headers, c)
}

/// `GET|POST /github/callback`: the auth-worker hands over the token pair (POST form
/// preferred: the token stays out of URLs). Stored in server memory, then a clean redirect.
fn callback(s: &AppState, headers: &HeaderMap, c: Callback) -> Response {
    let expected = read_cookie(headers, STATE_COOKIE).unwrap_or_default();
    let ok = !s.cfg.github.login_url.is_empty()
        && expected.len() >= 32
        && expected == c.state
        && !c.access_token.is_empty();
    if ok {
        github::set_session(Session::new(
            c.access_token,
            c.refresh_token,
            c.expires_in.and_then(|e| e.parse().ok()),
        ));
    }
    let to = if ok {
        "/?github=connected"
    } else {
        "/?github=failed"
    };
    let mut res = Redirect::to(to).into_response();
    if let Some(c) = state_cookie(s, "", 0) {
        res.headers_mut().insert(header::SET_COOKIE, c);
    }
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res.headers_mut().insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    res
}

/// `POST /github/logout`: forget the sign-in token (the env token, if any, stays).
async fn logout(State(s): State<AppState>, headers: HeaderMap) -> Response {
    if !same_origin(&s, &headers) {
        return fail(StatusCode::FORBIDDEN, "cross-origin request");
    }
    github::clear_session();
    StatusCode::NO_CONTENT.into_response()
}

#[derive(Deserialize)]
struct ExportForm {
    ids: String,
    /// `files` (one Markdown file per conversation, default) or `combined`.
    #[serde(default)]
    format: String,
    repo: String,
    /// Empty: the repository's default branch.
    #[serde(default)]
    branch: String,
    /// Folder inside the repository; empty: the root.
    #[serde(default)]
    path: String,
    /// File name of a `combined` export.
    #[serde(default)]
    name: String,
    #[serde(default)]
    message: String,
}

fn md_name(name: &str) -> Result<String, GithubError> {
    let n = name.trim();
    if n.is_empty() {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        return Ok(format!("threads-{secs}.md"));
    }
    if n.contains('/') {
        return Err(GithubError::Invalid(
            "file name must not contain `/`".into(),
        ));
    }
    let n = github::clean_path(n)?;
    Ok(if n.ends_with(".md") {
        n
    } else {
        format!("{n}.md")
    })
}

/// `POST /export/github`: commit the conversations as Markdown. Answers
/// `{repo, branch, files: [{path, url, updated}]}`; on a failure part-way also `error`.
async fn export(
    State(s): State<AppState>,
    headers: HeaderMap,
    Form(f): Form<ExportForm>,
) -> Response {
    if !same_origin(&s, &headers) {
        return fail(StatusCode::FORBIDDEN, "cross-origin request");
    }
    let combined = match f.format.as_str() {
        "" | "files" => false,
        "combined" => true,
        _ => {
            return fail(
                StatusCode::BAD_REQUEST,
                "format must be `files` or `combined`",
            );
        }
    };
    let ids = match parse_ids(&f.ids) {
        Ok(ids) if !ids.is_empty() => ids,
        Ok(_) => return fail(StatusCode::BAD_REQUEST, "no threads to export"),
        Err(e) => return fail(e.0, e.1),
    };
    let cap = if combined { MAX_THREADS } else { MAX_FILES };
    if ids.len() > cap {
        return fail(
            StatusCode::BAD_REQUEST,
            format!("too many conversations ({}); at most {cap} here", ids.len()),
        );
    }
    let Some((client, src)) = github::client(&s.cfg.github).await else {
        return not_connected();
    };
    let checked = github::check_repo(&f.repo)
        .and_then(|()| github::clean_path(&f.path))
        .and_then(|dir| {
            Ok((
                dir,
                if combined {
                    Some(md_name(&f.name)?)
                } else {
                    None
                },
            ))
        });
    let (dir, combined_name) = match checked {
        Ok(x) => x,
        Err(e) => return gh_fail(e, src),
    };
    let branch = match f.branch.trim() {
        "" => match client.default_branch(&f.repo).await {
            Ok(b) => b,
            Err(e) => return gh_fail(e, src),
        },
        b => b.to_string(),
    };

    let loaded =
        s.db.call(move |c| {
            let mut out = Vec::new();
            for id in ids {
                if let Some(t) = threads::get_thread(c, id)? {
                    out.push((id, t.subject, threads::thread_messages(c, id)?));
                }
            }
            Ok(out)
        })
        .await;
    let loaded = match loaded {
        Ok(l) if !l.is_empty() => l,
        Ok(_) => return fail(StatusCode::NOT_FOUND, "no such conversations"),
        Err(e) => {
            tracing::error!(error = %e, "github export: load failed");
            return fail(StatusCode::INTERNAL_SERVER_ERROR, "database error");
        }
    };
    let n = loaded.len();
    let default_msg = match loaded.as_slice() {
        [(_, subject, _)] => {
            let short: String = subject.chars().take(60).collect();
            format!("Export email: {short}")
        }
        _ => format!("Export {n} email conversations"),
    };
    let message = match f.message.trim() {
        "" => default_msg,
        m => m.chars().take(500).collect(),
    };

    let mut files: Vec<(String, String)> = Vec::new();
    if let Some(name) = combined_name {
        let md: Vec<String> = loaded
            .iter()
            .map(|(_, subject, msgs)| thread_markdown(subject, msgs))
            .collect();
        files.push((name, md.join("\n---\n\n")));
    } else {
        let mut used = HashSet::new();
        for (id, subject, msgs) in &loaded {
            let name = file_name(subject, *id);
            if used.insert(name.clone()) {
                files.push((name, thread_markdown(subject, msgs)));
            }
        }
    }

    let mut done: Vec<Committed> = Vec::new();
    for (name, md) in files {
        let path = if dir.is_empty() {
            name
        } else {
            format!("{dir}/{name}")
        };
        match client
            .put_file(&f.repo, &branch, &path, md.as_bytes(), &message)
            .await
        {
            Ok(c) => done.push(c),
            Err(e) => {
                let mut res = gh_fail(e, src);
                if !done.is_empty() {
                    let status = res.status();
                    let err = format!("stopped after {} of {n} files", done.len());
                    res = (
                        status,
                        Json(json!({ "error": err, "repo": f.repo, "branch": branch, "files": done })),
                    )
                        .into_response();
                }
                return res;
            }
        }
    }
    Json(json!({ "repo": f.repo, "branch": branch, "files": done })).into_response()
}
