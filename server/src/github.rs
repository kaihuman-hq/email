//! GitHub client for "export to a repository" (docs/kaihuman-integration.md): list repos
//! and branches, create or update one file per commit through the contents API.
//!
//! Token: the kaihuman sign-in session (server memory only, never sent to the browser)
//! or, as a fallback, the env var named by `github.token_env`.

use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::config::{GithubConfig, resolve_secret};

#[derive(Debug, thiserror::Error)]
pub enum GithubError {
    #[error("GitHub rejected the token; sign in again")]
    Unauthorized,
    #[error("{0}")]
    Invalid(String),
    #[error("GitHub: {0}")]
    Api(String),
    #[error("GitHub request failed: {0}")]
    Http(String),
}

fn invalid<T>(msg: &str) -> Result<T, GithubError> {
    Err(GithubError::Invalid(msg.into()))
}

/// `owner/name`, as GitHub spells repositories.
pub fn check_repo(repo: &str) -> Result<(), GithubError> {
    let ok = |s: &str| {
        !s.is_empty()
            && s.len() <= 100
            && s != "."
            && s != ".."
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    match repo.split_once('/') {
        Some((o, n)) if ok(o) && ok(n) => Ok(()),
        _ => invalid("repository must be `owner/name`"),
    }
}

pub fn check_branch(branch: &str) -> Result<(), GithubError> {
    let bad = branch.is_empty()
        || branch.len() > 255
        || branch.starts_with(['/', '-'])
        || branch.ends_with('/')
        || branch.contains("..")
        || branch
            .chars()
            .any(|c| c.is_control() || " ~^:?*[\\".contains(c));
    if bad {
        return invalid("bad branch name");
    }
    Ok(())
}

/// Normalise a folder or file path inside the repo: no leading / trailing slash, no
/// `.` / `..` / empty segments, no control characters or backslashes. `""` = repo root.
pub fn clean_path(path: &str) -> Result<String, GithubError> {
    let p = path.trim().trim_matches('/');
    if p.is_empty() {
        return Ok(String::new());
    }
    if p.len() > 512 {
        return invalid("path too long");
    }
    for seg in p.split('/') {
        let t = seg.trim();
        if t.is_empty() || t == "." || t == ".." || t != seg {
            return invalid("bad path segment");
        }
        if seg.chars().any(|c| c.is_control() || c == '\\') {
            return invalid("bad character in path");
        }
    }
    Ok(p.to_string())
}

/// Percent-encode everything but RFC 3986 unreserved characters.
fn enc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn enc_path(path: &str) -> String {
    path.split('/').map(enc).collect::<Vec<_>>().join("/")
}

/// Standard base64 with padding (the contents API wants it).
pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repo {
    pub full_name: String,
    pub default_branch: String,
}

/// One file written by [`Client::put_file`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Committed {
    pub path: String,
    /// Link to the file on GitHub.
    pub url: String,
    /// `true` when an existing file was replaced.
    pub updated: bool,
}

pub struct Client {
    http: reqwest::Client,
    base: String,
    token: String,
}

impl Client {
    pub fn new(api_base: &str, token: String) -> Self {
        Self {
            http: crate::sender::http_client(),
            base: api_base.trim_end_matches('/').to_string(),
            token,
        }
    }

    /// End the sign-in session if this client's token is (still) the session's.
    pub fn forget_session(&self) {
        clear_session_if(&self.token);
    }

    fn req(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        self.http
            .request(method, format!("{}{path}", self.base))
            .bearer_auth(&self.token)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .header("User-Agent", "email-client")
    }

    /// Send; `Ok(None)` for 404 when `missing_ok`.
    async fn send(
        &self,
        req: reqwest::RequestBuilder,
        missing_ok: bool,
    ) -> Result<Option<serde_json::Value>, GithubError> {
        // reqwest errors can carry the URL but never the Authorization header.
        let resp = req
            .send()
            .await
            .map_err(|e| GithubError::Http(e.without_url().to_string()))?;
        let status = resp.status().as_u16();
        if status == 404 && missing_ok {
            return Ok(None);
        }
        let body: serde_json::Value = resp.json().await.unwrap_or(serde_json::Value::Null);
        if (200..300).contains(&status) {
            return Ok(Some(body));
        }
        if status == 401 {
            return Err(GithubError::Unauthorized);
        }
        let msg: String = body["message"]
            .as_str()
            .unwrap_or("request failed")
            .chars()
            .take(200)
            .collect();
        Err(GithubError::Api(match status {
            403 => format!("{msg} (no access; check the token's repository permissions)"),
            404 => format!("{msg} (repository, branch or path not found, or no access)"),
            409 => format!("{msg} (the file changed meanwhile; try again)"),
            _ => format!("{msg} (http {status})"),
        }))
    }

    async fn get(&self, path: &str) -> Result<serde_json::Value, GithubError> {
        Ok(self
            .send(self.req(reqwest::Method::GET, path), false)
            .await?
            .unwrap_or_default())
    }

    /// Login name of the token's user.
    pub async fn login(&self) -> Result<String, GithubError> {
        let v = self.get("/user").await?;
        Ok(v["login"].as_str().unwrap_or_default().to_string())
    }

    /// Repositories the token can push to, most recently pushed first (first 100).
    pub async fn repos(&self) -> Result<Vec<Repo>, GithubError> {
        let v = self.get("/user/repos?per_page=100&sort=pushed").await?;
        let list = v.as_array().cloned().unwrap_or_default();
        Ok(list
            .iter()
            .filter(|r| r["permissions"]["push"].as_bool().unwrap_or(true))
            .filter_map(|r| {
                Some(Repo {
                    full_name: r["full_name"].as_str()?.to_string(),
                    default_branch: r["default_branch"].as_str().unwrap_or("main").to_string(),
                })
            })
            .collect())
    }

    pub async fn default_branch(&self, repo: &str) -> Result<String, GithubError> {
        check_repo(repo)?;
        let v = self.get(&format!("/repos/{repo}")).await?;
        Ok(v["default_branch"].as_str().unwrap_or("main").to_string())
    }

    /// Branch names (first 100).
    pub async fn branches(&self, repo: &str) -> Result<Vec<String>, GithubError> {
        check_repo(repo)?;
        let v = self
            .get(&format!("/repos/{repo}/branches?per_page=100"))
            .await?;
        let list = v.as_array().cloned().unwrap_or_default();
        Ok(list
            .iter()
            .filter_map(|b| b["name"].as_str().map(str::to_string))
            .collect())
    }

    /// Create or replace `path` on `branch` in one commit.
    pub async fn put_file(
        &self,
        repo: &str,
        branch: &str,
        path: &str,
        content: &[u8],
        message: &str,
    ) -> Result<Committed, GithubError> {
        check_repo(repo)?;
        check_branch(branch)?;
        let path = clean_path(path)?;
        if path.is_empty() {
            return invalid("file path is empty");
        }
        let url = format!("/repos/{repo}/contents/{}", enc_path(&path));
        let existing = self
            .send(
                self.req(reqwest::Method::GET, &format!("{url}?ref={}", enc(branch))),
                true,
            )
            .await?;
        let sha = match &existing {
            Some(v) if v.is_array() => return invalid("path is a folder in the repository"),
            Some(v) => v["sha"].as_str().map(str::to_string),
            None => None,
        };
        let mut body = serde_json::json!({
            "message": message,
            "content": base64(content),
            "branch": branch,
        });
        if let Some(sha) = &sha {
            body["sha"] = serde_json::Value::String(sha.clone());
        }
        let v = self
            .send(self.req(reqwest::Method::PUT, &url).json(&body), false)
            .await?
            .unwrap_or_default();
        Ok(Committed {
            url: v["content"]["html_url"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            path,
            updated: sha.is_some(),
        })
    }
}

/// Where the active token came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// kaihuman GitHub sign-in (this process' memory).
    Kaihuman,
    /// `github.token_env`.
    Env,
}

/// Token pair handed over by the kaihuman auth-worker.
#[derive(Clone, Deserialize)]
pub struct Session {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    /// Seconds until `access_token` expires (GitHub App user tokens: 8 hours).
    #[serde(default)]
    pub expires_in: Option<u64>,
    #[serde(skip)]
    expires_at: Option<u64>,
}

impl Session {
    pub fn new(
        access_token: String,
        refresh_token: Option<String>,
        expires_in: Option<u64>,
    ) -> Self {
        Self {
            access_token,
            refresh_token,
            expires_in,
            expires_at: None,
        }
    }
}

// One user, one process: the sign-in token lives here and nowhere else (not in the
// database, not in a cookie). A restart means signing in again.
static SESSION: Mutex<Option<Session>> = Mutex::new(None);

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn session() -> Option<Session> {
    SESSION.lock().ok().and_then(|g| g.clone())
}

pub fn set_session(mut s: Session) {
    s.expires_at = s.expires_in.map(|e| now() + e);
    s.refresh_token = s.refresh_token.filter(|r| !r.is_empty());
    if let Ok(mut g) = SESSION.lock() {
        *g = Some(s);
    }
}

pub fn clear_session() {
    if let Ok(mut g) = SESSION.lock() {
        *g = None;
    }
}

/// Forget the sign-in session, but only when `access_token` is still the stored one (a
/// late 401 for an old token must not end a session that was renewed meanwhile).
pub fn clear_session_if(access_token: &str) {
    if let Ok(mut g) = SESSION.lock()
        && g.as_ref().is_some_and(|s| s.access_token == access_token)
    {
        *g = None;
    }
}

// The sign-in a browser started and has not finished: (state, unix expiry). Kept here,
// not in a cookie: a sibling `*.kaihuman.com` site could plant a cookie, not this.
static PENDING: Mutex<Option<(String, u64)>> = Mutex::new(None);
const PENDING_SECS: u64 = 600;

/// Start a sign-in: a fresh random `state`, valid once for 10 minutes.
pub fn begin_login() -> String {
    let state = uuid::Uuid::new_v4().simple().to_string();
    if let Ok(mut g) = PENDING.lock() {
        *g = Some((state.clone(), now() + PENDING_SECS));
    }
    state
}

/// `true` when `state` is the pending sign-in. Any attempt uses it up.
pub fn finish_login(state: &str) -> bool {
    let pending = PENDING.lock().ok().and_then(|mut g| g.take());
    matches!(pending, Some((s, until)) if until > now() && !state.is_empty() && s == state)
}

enum Refreshed {
    Ok(Session),
    /// The worker refused the refresh token: sign in again.
    Rejected,
    /// Network or worker trouble: keep the session, try again later.
    Unavailable,
}

/// `POST refresh_url {"refresh_token"}` → new pair (the worker holds the client secret).
async fn refresh(url: &str, refresh_token: &str) -> Refreshed {
    let sent = crate::sender::http_client()
        .post(url)
        .json(&serde_json::json!({ "refresh_token": refresh_token }))
        .send()
        .await;
    let Ok(resp) = sent else {
        return Refreshed::Unavailable;
    };
    if resp.status().is_client_error() {
        return Refreshed::Rejected;
    }
    if !resp.status().is_success() {
        return Refreshed::Unavailable;
    }
    match resp.json::<Session>().await {
        Ok(s) if !s.access_token.is_empty() => Refreshed::Ok(s),
        _ => Refreshed::Unavailable,
    }
}

// GitHub refresh tokens are single use: one refresh at a time.
static REFRESHING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn fresh(s: &Session) -> bool {
    s.expires_at.is_none_or(|t| t > now() + 60)
}

/// The sign-in token, renewed when it is about to expire.
async fn session_token(cfg: &GithubConfig) -> Option<String> {
    let s = session()?;
    if fresh(&s) {
        return Some(s.access_token);
    }
    let _one = REFRESHING.lock().await;
    // Another request may have renewed it while this one waited.
    let s = session()?;
    if fresh(&s) {
        return Some(s.access_token);
    }
    let renewed = match (&s.refresh_token, cfg.refresh_url.is_empty()) {
        (Some(r), false) => refresh(&cfg.refresh_url, r).await,
        _ => Refreshed::Rejected,
    };
    match renewed {
        Refreshed::Ok(n) => {
            let access = n.access_token.clone();
            set_session(n);
            Some(access)
        }
        Refreshed::Rejected => {
            clear_session_if(&s.access_token);
            None
        }
        Refreshed::Unavailable => None,
    }
}

/// The token to use now: sign-in session first, then the env token. `None`: not connected.
pub async fn token(cfg: &GithubConfig) -> Option<(String, Source)> {
    if let Some(t) = session_token(cfg).await {
        return Some((t, Source::Kaihuman));
    }
    resolve_secret(&cfg.token_env)
        .ok()
        .map(|t| (t, Source::Env))
}

/// Client for the active token.
pub async fn client(cfg: &GithubConfig) -> Option<(Client, Source)> {
    let (t, src) = token(cfg).await?;
    Some((Client::new(&cfg.api_base, t), src))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_rfc4648_vectors() {
        for (i, o) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(i.as_bytes()), o);
        }
        assert_eq!(base64(&[0xfb, 0xff, 0xfe]), "+//+");
    }

    #[test]
    fn repo_branch_and_path_are_validated() {
        assert!(check_repo("kaihuman-hq/email").is_ok());
        for bad in ["", "x", "a/b/c", "a/..", "a b/c", "a/b?x=1", "../x"] {
            assert!(check_repo(bad).is_err(), "{bad}");
        }
        assert!(check_branch("feature/x-1").is_ok());
        for bad in ["", "a..b", "-x", "/x", "x/", "a b", "a:b", "a\nb"] {
            assert!(check_branch(bad).is_err(), "{bad}");
        }
        assert_eq!(clean_path(" /emails/2026/ ").unwrap(), "emails/2026");
        assert_eq!(clean_path("/").unwrap(), "");
        for bad in ["a/../b", "..", "a//b", "a/./b", "a\\b", "a/ b", "a\0"] {
            assert!(clean_path(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn paths_are_percent_encoded_per_segment() {
        assert_eq!(enc_path("mé/a b#?.md"), "m%C3%A9/a%20b%23%3F.md");
        assert_eq!(enc("feature/x"), "feature%2Fx");
    }
}
