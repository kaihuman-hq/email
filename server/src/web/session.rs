//! Server-side sessions (round 3, A2). The cookie carries a random 256-bit id (lowercase hex);
//! the DB keeps only its SHA-256 (`db::auth`). Idle 7 d, absolute 30 d, new id at every login.
//! Cookie name: `mail_session` on loopback http, else `__Host-mail_session` (+ `Secure`).

use axum::http::{HeaderMap, header};
use ring::digest::{SHA256, digest};
use ring::rand::{SecureRandom, SystemRandom};
use rusqlite::Connection;

use crate::db::DbResult;
use crate::db::auth;

/// Absolute lifetime of a `full` session.
pub const ABSOLUTE_SECS: i64 = 30 * 24 * 3600;
/// Lifetime of an `enrol` session.
pub const ENROL_SECS: i64 = 15 * 60;
/// Step-up window granted at login.
pub const STEPUP_SECS: i64 = 600;
/// The cookie name before A2 (token hex) and on loopback http now.
pub const PLAIN_NAME: &str = "mail_session";
/// Cookie name on every other `base_url`.
pub const HOST_NAME: &str = "__Host-mail_session";

/// Scope of a browser session (everything but the API).
pub const SCOPE_FULL: &str = "full";
/// Scope of a break-glass enrol session (`auth::enrol_allowed` paths only).
pub const SCOPE_ENROL: &str = "enrol";
/// Scope of a paired phone (Bearer token, `db::devices`): `/api/v1/` only.
pub const SCOPE_API: &str = "api";

/// The live session of a request (request extension set by `auth::require_auth`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Current {
    pub id_hash: String,
    pub scope: String,
    pub stepup_until: i64,
    pub created: i64,
}

/// `http://127.0.0.1…`, `http://localhost…`, `http://[::1]…`.
pub fn is_loopback_http(base_url: &str) -> bool {
    let Some(rest) = base_url.trim().strip_prefix("http://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = if host.starts_with("[::1]") {
        "[::1]"
    } else {
        host.split(':').next().unwrap_or("")
    };
    matches!(host, "127.0.0.1" | "localhost" | "[::1]")
}

pub fn cookie_name(base_url: &str) -> &'static str {
    if is_loopback_http(base_url) {
        PLAIN_NAME
    } else {
        HOST_NAME
    }
}

fn attrs(base_url: &str) -> &'static str {
    if is_loopback_http(base_url) {
        "HttpOnly; SameSite=Lax; Path=/"
    } else {
        "Secure; HttpOnly; SameSite=Lax; Path=/"
    }
}

fn to_hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Lowercase hex SHA-256 of a raw session id (the DB key).
pub fn hash_id(raw: &str) -> String {
    to_hex(digest(&SHA256, raw.as_bytes()).as_ref())
}

/// 32 random bytes as 64 lowercase hex chars.
pub fn new_id() -> String {
    let mut b = [0u8; 32];
    // SystemRandom only fails when the OS has no randomness at all.
    SystemRandom::new()
        .fill(&mut b)
        .expect("system randomness unavailable");
    to_hex(&b)
}

/// Store a new session (`full`: 30 d, `enrol`: 15 min; step-up window from now) and return
/// its raw id (the cookie value).
pub fn create(conn: &Connection, scope: &str, label: &str, now: i64) -> DbResult<String> {
    create_with(conn, scope, label, now, true)
}

/// [`create`]; `stepup = false` starts without a step-up window (`stepup_until = 0`).
fn create_with(
    conn: &Connection,
    scope: &str,
    label: &str,
    now: i64,
    stepup: bool,
) -> DbResult<String> {
    let raw = new_id();
    let life = if scope == "enrol" {
        ENROL_SECS
    } else {
        ABSOLUTE_SECS
    };
    auth::insert_session(
        conn,
        &hash_id(&raw),
        now,
        now + life,
        label,
        if stepup { now + STEPUP_SECS } else { 0 },
        scope,
    )?;
    Ok(raw)
}

/// Login: delete the session the request came with (if any), create a new one and return
/// the `Set-Cookie` value. `stepup`: open the step-up window now (false: the session needs
/// a passkey assertion before sensitive changes).
pub fn rotate(
    conn: &Connection,
    base_url: &str,
    old_raw: Option<&str>,
    scope: &str,
    label: &str,
    now: i64,
    stepup: bool,
) -> DbResult<String> {
    if let Some(old) = old_raw {
        auth::delete_session(conn, &hash_id(old))?;
    }
    let raw = create_with(conn, scope, label, now, stepup)?;
    let max_age = if scope == "enrol" {
        ENROL_SECS
    } else {
        ABSOLUTE_SECS
    };
    Ok(set_cookie(base_url, &raw, max_age))
}

/// `Set-Cookie` value for a session id.
pub fn set_cookie(base_url: &str, raw: &str, max_age: i64) -> String {
    format!(
        "{}={raw}; {}; Max-Age={max_age}",
        cookie_name(base_url),
        attrs(base_url)
    )
}

/// `Set-Cookie` value that deletes the session cookie.
pub fn clear_cookie(base_url: &str) -> String {
    format!("{}=; {}; Max-Age=0", cookie_name(base_url), attrs(base_url))
}

/// `Set-Cookie` value that deletes the legacy plain-name cookie on a non-loopback config.
pub const CLEAR_LEGACY: &str = "mail_session=; Max-Age=0; Path=/";

/// Value of cookie `name` in the request, if any.
pub fn read_cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|raw| raw.split(';'))
        .filter_map(|p| p.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v)
}

/// The raw session id the request carries under this config's cookie name.
pub fn from_headers<'a>(headers: &'a HeaderMap, base_url: &str) -> Option<&'a str> {
    read_cookie(headers, cookie_name(base_url)).filter(|v| !v.is_empty())
}

/// Look a raw id up: the live session (with `last_seen` refreshed, at most once per 60 s),
/// or `None`. Anything that is not 64 hex chars (such as an old token-hex cookie) never
/// matches.
pub fn lookup(conn: &Connection, raw: &str, now: i64) -> DbResult<Option<Current>> {
    if raw.len() != 64 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Ok(None);
    }
    let h = hash_id(raw);
    let Some(row) = auth::get_session(conn, &h, now)? else {
        return Ok(None);
    };
    auth::touch_session(conn, &h, now)?;
    Ok(Some(Current {
        id_hash: row.id_hash,
        scope: row.scope,
        stepup_until: row.stepup_until,
        created: row.created,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_detection() {
        for b in [
            "http://127.0.0.1:8080",
            "http://localhost",
            "http://localhost:3000/",
            "http://[::1]:8080",
        ] {
            assert!(is_loopback_http(b), "{b}");
        }
        for b in [
            "https://127.0.0.1",
            "https://mail.test",
            "http://mail.lan",
            "http://localhost.evil.test",
            "http://127.0.0.1.evil.test",
        ] {
            assert!(!is_loopback_http(b), "{b}");
        }
    }

    #[test]
    fn ids_and_cookies() {
        let a = new_id();
        assert_eq!(a.len(), 64);
        assert_ne!(a, new_id());
        assert_eq!(hash_id("abc").len(), 64);
        assert_eq!(
            set_cookie("https://m.test", "x", 9),
            "__Host-mail_session=x; Secure; HttpOnly; SameSite=Lax; Path=/; Max-Age=9"
        );
        assert_eq!(
            clear_cookie("http://localhost"),
            "mail_session=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0"
        );
        let mut h = HeaderMap::new();
        h.insert(header::COOKIE, "a=1; mail_session=xy".parse().unwrap());
        assert_eq!(from_headers(&h, "http://localhost"), Some("xy"));
        assert_eq!(from_headers(&h, "https://m.test"), None);
    }

    #[test]
    fn create_lookup_rotate() {
        let mut c = Connection::open_in_memory().unwrap();
        crate::db::migrate(&mut c).unwrap();
        let raw = create(&c, "full", "", 1000).unwrap();
        let cur = lookup(&c, &raw, 1001).unwrap().unwrap();
        assert_eq!((cur.scope.as_str(), cur.stepup_until), ("full", 1600));
        assert!(lookup(&c, "zz", 1001).unwrap().is_none());
        let set = rotate(&c, "http://localhost", Some(&raw), "full", "", 1002, false).unwrap();
        assert!(lookup(&c, &raw, 1003).unwrap().is_none(), "old id gone");
        let new = set.split(';').next().unwrap().split_once('=').unwrap().1;
        assert_eq!(lookup(&c, new, 1003).unwrap().unwrap().stepup_until, 0);
        let e = create(&c, "enrol", "", 0).unwrap();
        assert!(lookup(&c, &e, ENROL_SECS).unwrap().is_none());
    }
}
