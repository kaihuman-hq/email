//! APNs transport for paired phones (mobile WP-S2): token-based provider auth (ES256 JWT signed
//! with the `.p8` key), HTTP/2 `POST /3/device/<token>`. Real delivery is a device check; tests use
//! a local fake over h2c (`tests/apns_fake_service.rs`).

use std::sync::Mutex;

use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};

use super::{b64url_decode, b64url_encode};
use crate::config::PushConfig;
use crate::db::devices::{self, PushTarget};
use crate::db::now_unix;
use crate::web::AppState;

pub const PRODUCTION: &str = "https://api.push.apple.com";
pub const SANDBOX: &str = "https://api.sandbox.push.apple.com";

/// Apple refuses a provider token refreshed more often than every 20 min or older than 60 min.
const JWT_TTL: i64 = 50 * 60;

/// What a notification says.
#[derive(Debug, Clone)]
pub struct Note {
    pub thrid: i64,
    /// Sender (title).
    pub from: String,
    /// Subject (body).
    pub subject: String,
}

/// One device's answer.
#[derive(Debug, Clone)]
pub struct ApnsResult {
    pub id_hash: String,
    pub status: Option<u16>,
    pub ok: bool,
    /// APNs `reason` (or a transport error).
    pub error: Option<String>,
}

pub struct Apns {
    key: EcdsaKeyPair,
    key_id: String,
    team_id: String,
    topic: String,
    client: reqwest::Client,
    /// (iat, jwt).
    cached: Mutex<Option<(i64, String)>>,
}

/// `.p8` text: PKCS#8 PEM, or the DER as base64 / base64url. Whitespace is ignored.
pub fn parse_key(text: &str) -> Option<Vec<u8>> {
    let body: String = text
        .lines()
        .filter(|l| !l.trim_start().starts_with("-----"))
        .flat_map(|l| l.chars())
        .filter(|c| !c.is_whitespace())
        .collect();
    if body.is_empty() {
        return None;
    }
    b64url_decode(&body).filter(|d| !d.is_empty())
}

impl Apns {
    pub fn new(pkcs8: &[u8], key_id: &str, team_id: &str, topic: &str) -> Option<Self> {
        let key = EcdsaKeyPair::from_pkcs8(
            &ECDSA_P256_SHA256_FIXED_SIGNING,
            pkcs8,
            &SystemRandom::new(),
        )
        .ok()?;
        let client = reqwest::Client::builder()
            .http2_prior_knowledge()
            .timeout(std::time::Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .ok()?;
        Some(Self {
            key,
            key_id: key_id.to_string(),
            team_id: team_id.to_string(),
            topic: topic.to_string(),
            client,
            cached: Mutex::new(None),
        })
    }

    /// From `[push] apns_*`: `Ok(None)` = APNs off (no key env named), `Err` = configured but
    /// incomplete or unreadable.
    pub fn from_config(cfg: &PushConfig) -> Result<Option<Self>, String> {
        if cfg.apns_key_env.is_empty() {
            return Ok(None);
        }
        if cfg.apns_key_id.is_empty() || cfg.apns_team_id.is_empty() || cfg.apns_topic.is_empty() {
            return Err("[push] apns_key_id, apns_team_id and apns_topic are required".into());
        }
        let text = crate::config::resolve_secret(&cfg.apns_key_env).map_err(|e| e.to_string())?;
        let der = parse_key(&text).ok_or("APNs key is not PEM / base64")?;
        Self::new(&der, &cfg.apns_key_id, &cfg.apns_team_id, &cfg.apns_topic)
            .map(Some)
            .ok_or_else(|| "APNs key is not PKCS#8 P-256".to_string())
    }

    fn sign(&self, iat: i64) -> Option<String> {
        let header = serde_json::json!({"alg": "ES256", "kid": self.key_id});
        let claims = serde_json::json!({"iss": self.team_id, "iat": iat});
        let msg = format!(
            "{}.{}",
            b64url_encode(header.to_string().as_bytes()),
            b64url_encode(claims.to_string().as_bytes())
        );
        let sig = self.key.sign(&SystemRandom::new(), msg.as_bytes()).ok()?;
        Some(format!("{msg}.{}", b64url_encode(sig.as_ref())))
    }

    /// The provider token, reused for [`JWT_TTL`].
    pub fn jwt(&self, now: i64) -> Option<String> {
        let mut c = self.cached.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((iat, jwt)) = c.as_ref()
            && now >= *iat
            && now - iat < JWT_TTL
        {
            return Some(jwt.clone());
        }
        let jwt = self.sign(now)?;
        *c = Some((now, jwt.clone()));
        Some(jwt)
    }
}

/// `{aps:{alert:{title,body}, badge, thread-id}, thrid}`; hidden = title "New mail" only.
pub fn payload(note: &Note, badge: i64, hide_content: bool) -> serde_json::Value {
    let thrid = note.thrid.to_string();
    let alert = if hide_content {
        serde_json::json!({"title": "New mail"})
    } else {
        serde_json::json!({"title": note.from, "body": note.subject})
    };
    serde_json::json!({
        "aps": {"alert": alert, "badge": badge, "thread-id": thrid},
        "thrid": thrid,
    })
}

fn base_for(env: &str) -> &'static str {
    if env == "sandbox" {
        SANDBOX
    } else {
        PRODUCTION
    }
}

enum Outcome {
    Ok(u16),
    /// Token is dead (410, or 400 BadDeviceToken / Unregistered).
    Gone(u16, String),
    Failed(Option<u16>, String),
}

/// Badge-only push: updates the app icon count, shows nothing.
pub fn badge_payload(badge: i64) -> serde_json::Value {
    serde_json::json!({"aps": {"badge": badge}})
}

async fn send_one(
    apns: &Apns,
    base: &str,
    jwt: &str,
    token: &str,
    priority: &str,
    body: &[u8],
) -> Outcome {
    if token.is_empty()
        || !token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Outcome::Gone(0, "BadDeviceToken".into());
    }
    let res = apns
        .client
        .post(format!("{base}/3/device/{token}"))
        .header("authorization", format!("bearer {jwt}"))
        .header("apns-topic", &apns.topic)
        .header("apns-push-type", "alert")
        .header("apns-priority", priority)
        .header("content-type", "application/json")
        .body(body.to_vec())
        .send()
        .await;
    let res = match res {
        Ok(r) => r,
        Err(e) => {
            return Outcome::Failed(None, format!("request failed: {}", e.without_url()));
        }
    };
    let st = res.status().as_u16();
    if res.status().is_success() {
        return Outcome::Ok(st);
    }
    let text = res.text().await.unwrap_or_default();
    let reason = serde_json::from_str::<serde_json::Value>(&text)
        .ok()
        .and_then(|v| v["reason"].as_str().map(str::to_string))
        .unwrap_or_else(|| format!("HTTP {st}"));
    // Only 410 means the token is gone; a 400 (e.g. a sandbox token sent to production) is
    // kept with its reason so `/security` can show why.
    if st == 410 {
        Outcome::Gone(st, reason)
    } else {
        Outcome::Failed(Some(st), reason)
    }
}

/// Pushes `note` to every device with an APNs token, badge = [`zero::badge_count`]. `base`
/// overrides the APNs host (tests); `None` picks production / sandbox by the device's `apns_env`.
///
/// [`zero::badge_count`]: crate::db::zero::badge_count
pub async fn push_devices(
    s: &AppState,
    apns: &Apns,
    note: &Note,
    base: Option<&str>,
) -> Vec<ApnsResult> {
    let badge =
        s.db.call(|c| crate::db::zero::badge_count(c))
            .await
            .unwrap_or(0);
    deliver(s, apns, base, "10", |t| {
        payload(note, badge, t.hide_content).to_string()
    })
    .await
}

/// Sets the app icon badge on every device to `badge` without an alert (priority 5).
pub async fn push_badge(
    s: &AppState,
    apns: &Apns,
    badge: i64,
    base: Option<&str>,
) -> Vec<ApnsResult> {
    let body = badge_payload(badge).to_string();
    deliver(s, apns, base, "5", |_| body.clone()).await
}

/// Alert without a thread (Sweep nudge): `{aps:{alert:{title,body}}, url}`, the app opens `url`.
pub async fn push_alert(
    s: &AppState,
    apns: &Apns,
    title: &str,
    body: &str,
    url: &str,
    base: Option<&str>,
) -> Vec<ApnsResult> {
    let payload = serde_json::json!({
        "aps": {"alert": {"title": title, "body": body}},
        "url": url,
    })
    .to_string();
    deliver(s, apns, base, "5", |_| payload.clone()).await
}

async fn deliver(
    s: &AppState,
    apns: &Apns,
    base: Option<&str>,
    priority: &str,
    body_for: impl Fn(&PushTarget) -> String,
) -> Vec<ApnsResult> {
    let targets: Vec<PushTarget> = match s.db.call(|c| devices::push_targets(c)).await {
        Ok(t) => t,
        Err(e) => {
            tracing::warn!(error = %e, "apns: cannot read devices");
            return Vec::new();
        }
    };
    if targets.is_empty() {
        return Vec::new();
    }
    let now = now_unix();
    let Some(jwt) = apns.jwt(now) else {
        tracing::warn!("apns: cannot sign the provider token");
        return Vec::new();
    };
    let mut out = Vec::with_capacity(targets.len());
    for t in targets {
        let body = body_for(&t);
        let host = base.unwrap_or_else(|| base_for(&t.apns_env));
        let outcome = send_one(apns, host, &jwt, &t.apns_token, priority, body.as_bytes()).await;
        let id = t.id_hash.clone();
        let r = match outcome {
            Outcome::Ok(st) => {
                let _ =
                    s.db.call(move |c| devices::mark_push(c, &id, now, None))
                        .await;
                ApnsResult {
                    id_hash: t.id_hash,
                    status: Some(st),
                    ok: true,
                    error: None,
                }
            }
            Outcome::Gone(st, reason) => {
                let _ = s.db.call(move |c| devices::drop_apns_token(c, &id)).await;
                ApnsResult {
                    id_hash: t.id_hash,
                    status: (st != 0).then_some(st),
                    ok: false,
                    error: Some(reason),
                }
            }
            Outcome::Failed(st, reason) => {
                let m = reason.clone();
                let _ =
                    s.db.call(move |c| devices::mark_push(c, &id, now, Some(&m)))
                        .await;
                ApnsResult {
                    id_hash: t.id_hash,
                    status: st,
                    ok: false,
                    error: Some(reason),
                }
            }
        };
        out.push(r);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apns() -> Apns {
        let der =
            EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &SystemRandom::new())
                .unwrap();
        Apns::new(der.as_ref(), "K", "T", "com.kaihuman.mail").unwrap()
    }

    #[test]
    fn jwt_is_cached_for_fifty_minutes() {
        let a = apns();
        let first = a.jwt(1_000).unwrap();
        assert_eq!(a.jwt(1_000 + 49 * 60).unwrap(), first);
        let next = a.jwt(1_000 + 50 * 60).unwrap();
        assert_ne!(next, first);
        assert_eq!(a.jwt(1_000 + 60 * 60).unwrap(), next);
    }

    #[test]
    fn config_off_incomplete_and_bad_key() {
        let mut cfg = PushConfig::default();
        assert!(Apns::from_config(&cfg).unwrap().is_none());
        cfg.apns_key_env = "APNS_KEY_SURELY_UNSET_IN_TESTS".into();
        assert!(Apns::from_config(&cfg).is_err());
        cfg.apns_key_id = "K".into();
        cfg.apns_team_id = "T".into();
        assert!(Apns::from_config(&cfg).is_err(), "env var unset");
    }

    #[test]
    fn production_and_sandbox_hosts() {
        assert_eq!(base_for("sandbox"), SANDBOX);
        assert_eq!(base_for("production"), PRODUCTION);
        assert_eq!(base_for(""), PRODUCTION);
    }
}
