//! OAuth helpers for the calendar connect flow (pure): scope, PKCE S256, session-bound `state`,
//! auth URL. The HTTP exchange lives elsewhere. Tokens are wrapped in [`Secret`].

use std::fmt;

use std::sync::OnceLock;

use ring::rand::SystemRandom;
use ring::{digest, hmac};

use super::urlencode;
use crate::auth::challenge;
use crate::push::b64url_encode;

/// The one scope we ask for (owned calendars' events only). If Google refuses it, the documented
/// fallback is `https://www.googleapis.com/auth/calendar.events`; never the full `calendar` scope.
pub const SCOPE: &str = "https://www.googleapis.com/auth/calendar.events.owned";

/// `state` lifetime in seconds.
pub const STATE_TTL: i64 = 600;
const PURPOSE: &str = "cal";

/// A token / key value; `Debug` and `Display` print `***`.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(s: impl Into<String>) -> Self {
        Self(s.into())
    }
    pub fn expose(&self) -> &str {
        &self.0
    }
}
impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("***")
    }
}
impl fmt::Display for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("***")
    }
}

/// S256 code challenge for a verifier: b64url(SHA-256(verifier)), no padding.
pub fn challenge_s256(verifier: &str) -> String {
    b64url_encode(digest::digest(&digest::SHA256, verifier.as_bytes()).as_ref())
}

/// Per-process HMAC key for PKCE verifiers (memory only; a restart voids open flows, as it
/// voids their `state`).
fn pkce_key() -> &'static hmac::Key {
    static KEY: OnceLock<hmac::Key> = OnceLock::new();
    KEY.get_or_init(|| {
        hmac::Key::generate(hmac::HMAC_SHA256, &SystemRandom::new())
            .expect("system randomness unavailable")
    })
}

/// PKCE verifier derived from the `state` token under a secret process key: no server state,
/// and seeing `state` (consent URL, redirect, history) does not reveal it. 43 chars of b64url.
pub fn verifier_for(state: &str) -> String {
    verifier_with(pkce_key(), state)
}

fn verifier_with(key: &hmac::Key, state: &str) -> String {
    let mut m = b"pkce".to_vec();
    m.extend_from_slice(state.as_bytes());
    b64url_encode(hmac::sign(key, &m).as_ref())
}

/// New `state` bound to the session hash, valid 10 minutes from `now`.
pub fn issue_state(session_hash: &str, now: i64) -> String {
    challenge::issue(PURPOSE, session_hash, now + STATE_TTL)
}

/// Check a returned `state` (MAC, session, expiry). The caller marks `nonce` used once with
/// `db::auth::mark_challenge_used(conn, &o.nonce, o.expires, now)`.
pub fn open_state(state: &str, session_hash: &str, now: i64) -> Option<challenge::Opened> {
    challenge::open(state, PURPOSE, session_hash, now)
}

/// The consent URL (Google's `auth_base` is a config value).
pub fn auth_url(
    auth_base: &str,
    client_id: &str,
    redirect_uri: &str,
    state: &str,
    code_challenge: &str,
) -> String {
    let q = [
        ("client_id", client_id),
        ("redirect_uri", redirect_uri),
        ("response_type", "code"),
        ("scope", SCOPE),
        ("state", state),
        ("code_challenge", code_challenge),
        ("code_challenge_method", "S256"),
        ("access_type", "offline"),
        ("prompt", "consent"),
        ("include_granted_scopes", "false"),
    ]
    .iter()
    .map(|(k, v)| format!("{k}={}", urlencode(v)))
    .collect::<Vec<_>>()
    .join("&");
    format!("{auth_base}?{q}")
}

/// True when the space-separated granted scopes contain [`SCOPE`].
pub fn scope_ok(granted: &str) -> bool {
    granted.split_whitespace().any(|s| s == SCOPE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn s256_matches_rfc7636_vector() {
        assert_eq!(
            challenge_s256("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn verifier_is_long_enough_and_stable() {
        let v = verifier_for("abc");
        assert!(v.len() >= 43);
        assert_eq!(v, verifier_for("abc"));
        assert_ne!(v, verifier_for("abd"));
        // Not computable from `state` alone (the old unkeyed derivation).
        let mut m = b"pkce".to_vec();
        m.extend_from_slice(b"abc");
        assert_ne!(
            v,
            b64url_encode(digest::digest(&digest::SHA256, &m).as_ref())
        );
        let other = hmac::Key::new(hmac::HMAC_SHA256, b"other");
        assert_ne!(v, verifier_with(&other, "abc"));
    }

    #[test]
    fn url_has_exact_scope_once() {
        let u = auth_url(
            "https://a.example/auth",
            "cid",
            "https://app.example/calendar/oauth/callback",
            "st",
            "ch",
        );
        assert!(u.starts_with("https://a.example/auth?client_id=cid&"));
        assert_eq!(u.matches("scope=").count(), 1);
        assert!(u.contains(&format!("scope={}", urlencode(SCOPE))));
        for p in [
            "response_type=code",
            "code_challenge_method=S256",
            "access_type=offline",
            "prompt=consent",
            "include_granted_scopes=false",
            "code_challenge=ch",
            "state=st",
            "redirect_uri=https%3A%2F%2Fapp.example%2Fcalendar%2Foauth%2Fcallback",
        ] {
            assert!(u.contains(p), "{p}");
        }
    }

    #[test]
    fn state_checks_session_and_expiry() {
        let s = issue_state("sess", 1000);
        let o = open_state(&s, "sess", 1000 + 599).unwrap();
        assert_eq!(o.expires, 1600);
        assert!(open_state(&s, "other", 1000).is_none());
        assert!(open_state(&s, "sess", 1600).is_none());
        assert!(open_state("junk", "sess", 1000).is_none());
    }

    #[test]
    fn scope_check() {
        assert!(scope_ok(&format!("openid {SCOPE}")));
        assert!(!scope_ok("https://www.googleapis.com/auth/calendar"));
        assert!(!scope_ok(&format!("{SCOPE}x")));
        assert!(!scope_ok(""));
    }

    #[test]
    fn secret_prints_stars() {
        let s = Secret::new("hunter2");
        assert_eq!(format!("{s:?}"), "***");
        assert_eq!(format!("{s}"), "***");
        assert_eq!(s.expose(), "hunter2");
    }
}
