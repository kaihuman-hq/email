//! Stateless WebAuthn challenges (review fix of A6). A challenge is
//! `nonce(16) || expires(u64 BE) || HMAC-SHA256(key, purpose, binding, nonce, expires)`,
//! b64url. Issuing writes nothing, so no anonymous request can push another client's
//! challenge out of a pool. The key is random per process (memory only): a restart
//! invalidates outstanding challenges. Single use is the caller's job
//! (`db::auth::mark_challenge_used` after a verified ceremony).
//! `binding` = the session `id_hash` for `reg` / `stepup`, empty for `login`.

use std::sync::OnceLock;

use ring::hmac;
use ring::rand::{SecureRandom, SystemRandom};

use crate::push::{b64url_decode, b64url_encode};

const NONCE: usize = 16;
const EXP: usize = 8;
const MAC: usize = 32;
const LEN: usize = NONCE + EXP + MAC;

/// A challenge that passed [`open`]: its nonce (b64url) and expiry, for the single-use mark.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opened {
    pub nonce: String,
    pub expires: i64,
}

fn process_key() -> &'static hmac::Key {
    static KEY: OnceLock<hmac::Key> = OnceLock::new();
    KEY.get_or_init(|| {
        // SystemRandom only fails when the OS has no randomness at all.
        hmac::Key::generate(hmac::HMAC_SHA256, &SystemRandom::new())
            .expect("system randomness unavailable")
    })
}

/// The MAC input; length prefixes keep (purpose, binding) pairs unambiguous.
fn mac_input(purpose: &str, binding: &str, nonce: &[u8], exp: &[u8]) -> Vec<u8> {
    let mut m = Vec::with_capacity(16 + purpose.len() + binding.len() + NONCE + EXP);
    for part in [purpose.as_bytes(), binding.as_bytes()] {
        m.extend_from_slice(&(part.len() as u64).to_be_bytes());
        m.extend_from_slice(part);
    }
    m.extend_from_slice(nonce);
    m.extend_from_slice(exp);
    m
}

/// A new challenge for `purpose` / `binding`, valid until `expires` (unix s).
pub fn issue_with(key: &hmac::Key, purpose: &str, binding: &str, expires: i64) -> String {
    let mut b = vec![0u8; NONCE];
    SystemRandom::new()
        .fill(&mut b)
        .expect("system randomness unavailable");
    let exp = (expires.max(0) as u64).to_be_bytes();
    let t = hmac::sign(key, &mac_input(purpose, binding, &b, &exp));
    b.extend_from_slice(&exp);
    b.extend_from_slice(t.as_ref());
    b64url_encode(&b)
}

/// Check MAC (constant time), purpose, binding and expiry (`now < expires`).
pub fn open_with(
    key: &hmac::Key,
    challenge: &str,
    purpose: &str,
    binding: &str,
    now: i64,
) -> Option<Opened> {
    if challenge.len() > 128 {
        return None;
    }
    let b = b64url_decode(challenge)?;
    if b.len() != LEN {
        return None;
    }
    let (nonce, rest) = b.split_at(NONCE);
    let (exp, mac) = rest.split_at(EXP);
    hmac::verify(key, &mac_input(purpose, binding, nonce, exp), mac).ok()?;
    let expires = i64::try_from(u64::from_be_bytes(exp.try_into().ok()?)).ok()?;
    (now < expires).then(|| Opened {
        nonce: b64url_encode(nonce),
        expires,
    })
}

/// [`issue_with`] under the process key.
pub fn issue(purpose: &str, binding: &str, expires: i64) -> String {
    issue_with(process_key(), purpose, binding, expires)
}

/// [`open_with`] under the process key.
pub fn open(challenge: &str, purpose: &str, binding: &str, now: i64) -> Option<Opened> {
    open_with(process_key(), challenge, purpose, binding, now)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> hmac::Key {
        hmac::Key::new(hmac::HMAC_SHA256, b"test key")
    }

    #[test]
    fn round_trip() {
        let k = key();
        let c = issue_with(&k, "stepup", "abc", 1000);
        assert_eq!(c.len(), 75);
        let o = open_with(&k, &c, "stepup", "abc", 999).unwrap();
        assert_eq!(o.expires, 1000);
        assert_eq!(o.nonce.len(), 22);
        assert_ne!(c, issue_with(&k, "stepup", "abc", 1000), "fresh nonce");
    }

    #[test]
    fn expired_rejected() {
        let k = key();
        let c = issue_with(&k, "login", "", 1000);
        assert!(open_with(&k, &c, "login", "", 1000).is_none());
        assert!(open_with(&k, &c, "login", "", 5000).is_none());
    }

    #[test]
    fn purpose_binding_and_key_checked() {
        let k = key();
        let c = issue_with(&k, "stepup", "sessA", 1000);
        assert!(open_with(&k, &c, "login", "sessA", 0).is_none());
        assert!(open_with(&k, &c, "stepup", "sessB", 0).is_none());
        assert!(open_with(&k, &c, "stepup", "", 0).is_none());
        // No ambiguity between purpose and binding bytes.
        let d = issue_with(&k, "ab", "c", 1000);
        assert!(open_with(&k, &d, "a", "bc", 0).is_none());
        let other = hmac::Key::new(hmac::HMAC_SHA256, b"other key");
        assert!(open_with(&other, &c, "stepup", "sessA", 0).is_none());
    }

    #[test]
    fn tampered_rejected() {
        let k = key();
        let c = issue_with(&k, "login", "", 1000);
        let raw = b64url_decode(&c).unwrap();
        for i in [0, NONCE, NONCE + EXP - 1, LEN - 1] {
            let mut t = raw.clone();
            t[i] ^= 1;
            assert!(
                open_with(&k, &b64url_encode(&t), "login", "", 0).is_none(),
                "{i}"
            );
        }
        // A later expiry with the old MAC.
        let mut t = raw.clone();
        t[NONCE..NONCE + EXP].copy_from_slice(&9999u64.to_be_bytes());
        assert!(open_with(&k, &b64url_encode(&t), "login", "", 0).is_none());
        assert!(
            open_with(&k, &c[..c.len() - 2], "login", "", 0).is_none(),
            "short"
        );
        assert!(open_with(&k, "", "login", "", 0).is_none());
        assert!(open_with(&k, "!!not b64!!", "login", "", 0).is_none());
    }

    #[test]
    fn process_key_round_trip() {
        let c = issue("reg", "h", i64::MAX);
        assert!(open(&c, "reg", "h", 0).is_some());
        assert!(open(&c, "reg", "x", 0).is_none());
    }
}
