//! Web Push without payload (VAPID, RFC 8292): the push tells the service worker "something
//! happened", it then fetches `GET /notify/pending`. No message encryption is needed.

use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair};
use tokio::sync::broadcast::error::RecvError;

use crate::db::push as store;
use crate::db::{DbError, now_unix};
use crate::web::notify_routes;
use crate::web::{AppState, UiEvent};

const B64URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

pub fn b64url_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for ch in data.chunks(3) {
        let n = (u32::from(ch[0]) << 16)
            | (u32::from(*ch.get(1).unwrap_or(&0)) << 8)
            | u32::from(*ch.get(2).unwrap_or(&0));
        for i in 0..=ch.len() {
            out.push(B64URL[((n >> (18 - 6 * i)) & 63) as usize] as char);
        }
    }
    out
}

/// Decodes base64url without padding (padding and standard-alphabet characters are tolerated).
pub fn b64url_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for b in s.trim_end_matches('=').bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// `scheme://host[:port]` of a push endpoint (the JWT `aud`).
pub fn audience(endpoint: &str) -> Option<String> {
    let (scheme, rest) = endpoint.split_once("://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    if !matches!(scheme, "https" | "http") || host.is_empty() || host.contains('@') {
        return None;
    }
    Some(format!("{scheme}://{host}"))
}

/// Known browser push services (exact host or subdomain of these).
const PUSH_HOSTS: [&str; 6] = [
    "fcm.googleapis.com",
    "android.googleapis.com",
    "push.services.mozilla.com",
    "push.apple.com",
    "notify.windows.com",
    "wns.windows.com",
];

/// https to an allowlisted push service (no port), or plain http on loopback (tests, mocks).
pub fn endpoint_allowed(endpoint: &str) -> bool {
    let Some(aud) = audience(endpoint) else {
        return false;
    };
    if aud == "http://127.0.0.1" || aud.starts_with("http://127.0.0.1:") {
        return true;
    }
    let Some(host) = aud.strip_prefix("https://") else {
        return false;
    };
    let host = host.to_ascii_lowercase();
    PUSH_HOSTS
        .iter()
        .any(|h| host == *h || host.ends_with(&format!(".{h}")))
}

/// Push client: timeout, never follows redirects (an allowed host must not bounce us elsewhere).
fn push_client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap_or_default()
}

pub struct Vapid {
    key: EcdsaKeyPair,
}

impl Vapid {
    pub fn from_pkcs8(der: &[u8]) -> Option<Self> {
        EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, der, &SystemRandom::new())
            .ok()
            .map(|key| Self { key })
    }

    pub fn generate() -> Option<(Self, Vec<u8>)> {
        let doc =
            EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &SystemRandom::new())
                .ok()?;
        let der = doc.as_ref().to_vec();
        Self::from_pkcs8(&der).map(|v| (v, der))
    }

    /// Uncompressed P-256 point (65 bytes), base64url.
    pub fn public_key(&self) -> String {
        b64url_encode(self.key.public_key().as_ref())
    }

    pub fn jwt(&self, aud: &str, sub: &str, now: i64) -> Option<String> {
        let header = b64url_encode(br#"{"typ":"JWT","alg":"ES256"}"#);
        let claims = serde_json::json!({"aud": aud, "exp": now + 12 * 3600, "sub": sub});
        let msg = format!("{header}.{}", b64url_encode(claims.to_string().as_bytes()));
        let sig = self.key.sign(&SystemRandom::new(), msg.as_bytes()).ok()?;
        Some(format!("{msg}.{}", b64url_encode(sig.as_ref())))
    }
}

/// The VAPID key: env var named by `[push] vapid_key_env`, else generated once and kept in
/// `app_kv.vapid_pkcs8`.
pub async fn vapid(s: &AppState) -> Result<Vapid, String> {
    if !s.cfg.push.vapid_key_env.is_empty() {
        let v =
            crate::config::resolve_secret(&s.cfg.push.vapid_key_env).map_err(|e| e.to_string())?;
        let der = b64url_decode(v.trim()).ok_or("vapid key is not base64url")?;
        return Vapid::from_pkcs8(&der).ok_or_else(|| "vapid key is not PKCS#8 P-256".to_string());
    }
    let stored =
        s.db.call(|c| store::kv_get(c, "vapid_pkcs8"))
            .await
            .map_err(|e| e.to_string())?;
    if let Some(v) = stored
        .and_then(|t| b64url_decode(&t))
        .and_then(|d| Vapid::from_pkcs8(&d))
    {
        return Ok(v);
    }
    let (v, der) = Vapid::generate().ok_or("cannot generate a VAPID key")?;
    let enc = b64url_encode(&der);
    s.db.call(move |c| store::kv_set(c, "vapid_pkcs8", &enc))
        .await
        .map_err(|e: DbError| e.to_string())?;
    Ok(v)
}

fn subject(s: &AppState) -> String {
    if s.cfg.push.subject.is_empty() {
        format!("mailto:{}", s.cfg.gmail.username)
    } else {
        s.cfg.push.subject.clone()
    }
}

/// Sends an empty push to every subscription. Returns (successes, error messages).
pub async fn push_all(s: &AppState) -> (usize, Vec<String>) {
    if !s.cfg.push.enabled {
        return (0, vec![]);
    }
    let subs = match s.db.call(|c| store::list_subscriptions(c)).await {
        Ok(v) => v,
        Err(e) => return (0, vec![e.to_string()]),
    };
    if subs.is_empty() {
        return (0, vec![]);
    }
    let key = match vapid(s).await {
        Ok(k) => k,
        Err(e) => return (0, vec![e]),
    };
    let client = push_client();
    let sub_claim = subject(s);
    let (mut ok, mut errors) = (0, vec![]);
    for sub in subs {
        let now = now_unix();
        let outcome = send_one(&client, &key, &sub_claim, &sub.endpoint, now).await;
        let ep = sub.endpoint.clone();
        match outcome {
            Ok(()) => {
                ok += 1;
                let _ = s.db.call(move |c| store::mark_ok(c, &ep, now)).await;
            }
            Err((Some(404 | 410), msg)) => {
                errors.push(msg);
                let _ = s.db.call(move |c| store::delete_subscription(c, &ep)).await;
            }
            Err((_, msg)) => {
                errors.push(msg.clone());
                let _ = s.db.call(move |c| store::mark_error(c, &ep, &msg)).await;
            }
        }
    }
    (ok, errors)
}

async fn send_one(
    client: &reqwest::Client,
    key: &Vapid,
    sub: &str,
    endpoint: &str,
    now: i64,
) -> Result<(), (Option<u16>, String)> {
    if !endpoint_allowed(endpoint) {
        return Err((None, "bad endpoint".to_string()));
    }
    let aud = audience(endpoint).ok_or((None, "bad endpoint".to_string()))?;
    let jwt = key
        .jwt(&aud, sub, now)
        .ok_or((None, "cannot sign".to_string()))?;
    let res = client
        .post(endpoint)
        .header("TTL", "86400")
        .header("Urgency", "high")
        .header(
            "Authorization",
            format!("vapid t={jwt}, k={}", key.public_key()),
        )
        .header("Content-Length", "0")
        .send()
        .await
        .map_err(|e| (None, format!("push request failed: {}", e.without_url())))?;
    let st = res.status();
    if st.is_success() {
        Ok(())
    } else {
        Err((Some(st.as_u16()), format!("push service answered {st}")))
    }
}

/// On every `NewMail` that deserves a notification: record a note and push to all devices.
pub async fn run_dispatcher(state: AppState) {
    let mut rx = state.ui_tx.subscribe();
    loop {
        let thrid = match rx.recv().await {
            Ok(UiEvent::NewMail { gm_thrid }) => gm_thrid,
            Ok(_) | Err(RecvError::Lagged(_)) => continue,
            Err(RecvError::Closed) => return,
        };
        let me = crate::web::routes::my_addrs(&state);
        let info = state
            .db
            .call(move |c| {
                let scope = notify_routes::scope(c)?;
                notify_routes::compute(c, &me, Some(thrid), &scope)
            })
            .await;
        let info = match info {
            Ok(i) if i.notify => i,
            Ok(_) => continue,
            Err(e) => {
                tracing::warn!(error = %e, "push dispatcher: notify check failed");
                continue;
            }
        };
        let body = format!("{}\n{}", info.subject, info.snippet);
        let now = now_unix();
        let from = info.from;
        let _ = state
            .db
            .call(move |c| {
                store::prune_notes(c, now)?;
                store::add_note(c, now, Some(thrid), &from, &body)
            })
            .await;
        let (_, errors) = push_all(&state).await;
        for e in errors {
            tracing::warn!(error = %e, "web push failed");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey};

    #[test]
    fn b64url_roundtrip() {
        for n in 0..20u8 {
            let d: Vec<u8> = (0..n)
                .map(|i| i.wrapping_mul(37).wrapping_add(250))
                .collect();
            assert_eq!(b64url_decode(&b64url_encode(&d)).unwrap(), d);
        }
        assert_eq!(b64url_encode(b"\xfb\xff"), "-_8");
        assert_eq!(b64url_encode(b"Ma"), "TWE");
        assert!(b64url_decode("a$").is_none());
    }

    #[test]
    fn audience_and_endpoint_rules() {
        assert_eq!(
            audience("https://fcm.googleapis.com/fcm/send/abc").as_deref(),
            Some("https://fcm.googleapis.com")
        );
        assert_eq!(
            audience("http://127.0.0.1:99/x?y").as_deref(),
            Some("http://127.0.0.1:99")
        );
        assert_eq!(audience("ftp://x/y"), None);
        assert!(endpoint_allowed("https://fcm.googleapis.com/fcm/send/x"));
        assert!(endpoint_allowed(
            "https://updates.push.services.mozilla.com/wpush/v2/x"
        ));
        assert!(endpoint_allowed("https://web.push.apple.com/x"));
        assert!(endpoint_allowed("https://db5.notify.windows.com/?token=x"));
        assert!(!endpoint_allowed("https://push.example/x"));
        assert!(!endpoint_allowed(
            "https://fcm.googleapis.com.evil.example/x"
        ));
        assert!(!endpoint_allowed(
            "https://evilfcm.googleapis.com.example/x"
        ));
        assert!(!endpoint_allowed("https://notfcm.googleapis.com/x"));
        assert!(!endpoint_allowed("https://fcm.googleapis.com:8443/x"));
        assert!(endpoint_allowed("http://127.0.0.1:8080/x"));
        assert!(!endpoint_allowed("http://push.example/x"));
        assert!(!endpoint_allowed("http://127.0.0.1.evil.example/x"));
        assert!(!endpoint_allowed("https://"));
    }

    #[test]
    fn jwt_verifies_against_public_key() {
        let (v, _) = Vapid::generate().unwrap();
        let pubkey = b64url_decode(&v.public_key()).unwrap();
        assert_eq!(pubkey.len(), 65);
        assert_eq!(pubkey[0], 4);
        let jwt = v
            .jwt("https://push.example", "mailto:a@b.c", 1_000)
            .unwrap();
        let parts: Vec<&str> = jwt.split('.').collect();
        assert_eq!(parts.len(), 3);
        assert_eq!(
            b64url_decode(parts[0]).unwrap(),
            br#"{"typ":"JWT","alg":"ES256"}"#
        );
        let claims: serde_json::Value =
            serde_json::from_slice(&b64url_decode(parts[1]).unwrap()).unwrap();
        assert_eq!(claims["aud"], "https://push.example");
        assert_eq!(claims["exp"], 1_000 + 43_200);
        assert_eq!(claims["sub"], "mailto:a@b.c");
        let sig = b64url_decode(parts[2]).unwrap();
        assert_eq!(sig.len(), 64);
        UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, &pubkey)
            .verify(format!("{}.{}", parts[0], parts[1]).as_bytes(), &sig)
            .unwrap();
    }
}
