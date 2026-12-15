//! APNs transport (`push::apns`) against a local fake APNs over HTTP/2 prior knowledge (h2c on
//! 127.0.0.1, the base URL is injected): path, headers, ES256 provider JWT, payload shape, the
//! "Hide content" variant and device cleanup by status.

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::extract::Request;
use axum::http::{HeaderMap, StatusCode, Version};
use axum::response::IntoResponse;
use axum::routing::any;
use email_server::config::Config;
use email_server::db::devices;
use email_server::db::{Db, now_unix};
use email_server::push::apns::{self, Apns, Note};
use email_server::push::{b64url_decode, b64url_encode};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use ring::rand::SystemRandom;
use ring::signature::{
    ECDSA_P256_SHA256_FIXED, ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair,
    UnparsedPublicKey,
};
use tokio::sync::{broadcast, mpsc};

type Seen = Arc<Mutex<Vec<(Version, String, HeaderMap, Bytes)>>>;

/// Answers by device token prefix: `ok*` 200, `gone*` 410 Unregistered, `bad*` 400
/// BadDeviceToken, `topic*` 400 BadTopic, `auth*` 403 InvalidProviderToken.
async fn fake_apns() -> (String, Seen) {
    let seen: Seen = Arc::default();
    let log = seen.clone();
    let app = Router::new().fallback(any(move |req: Request| {
        let log = log.clone();
        async move {
            let path = req.uri().path().to_string();
            let token = path.rsplit('/').next().unwrap_or_default().to_string();
            let (parts, body) = req.into_parts();
            let body = axum::body::to_bytes(body, 1 << 16)
                .await
                .unwrap_or_default();
            log.lock()
                .unwrap()
                .push((parts.version, path, parts.headers, body));
            let (code, reason) = if token.starts_with("ok") {
                return StatusCode::OK.into_response();
            } else if token.starts_with("gone") {
                (410, "Unregistered")
            } else if token.starts_with("bad") {
                (400, "BadDeviceToken")
            } else if token.starts_with("topic") {
                (400, "BadTopic")
            } else {
                (403, "InvalidProviderToken")
            };
            (
                StatusCode::from_u16(code).unwrap(),
                [("content-type", "application/json")],
                format!(r#"{{"reason":"{reason}"}}"#),
            )
                .into_response()
        }
    }));
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    (base, seen)
}

fn state() -> AppState {
    let toml = "[server]\nauth_token_env = \"PATH\"\n[gmail]\nusername = \"me@gmail.com\"\n";
    let cfg = Arc::new(Config::from_toml_str(toml).unwrap());
    let (ui_tx, _) = broadcast::channel(16);
    let (imap_tx, _rx) = mpsc::channel(16);
    AppState {
        senders: Arc::new(SenderRegistry::new(cfg.identities.clone())),
        cfg,
        db: Db::open_in_memory().unwrap(),
        ui_tx,
        imap_tx,
    }
}

/// A fresh P-256 key: (PKCS#8 DER, uncompressed public point).
fn test_key() -> (Vec<u8>, Vec<u8>) {
    let rng = SystemRandom::new();
    let doc = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
    let der = doc.as_ref().to_vec();
    let kp = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &der, &rng).unwrap();
    (der, kp.public_key().as_ref().to_vec())
}

async fn add_device(s: &AppState, id: &str, token: &str, env: &str, hide: bool) {
    let (id, token, env) = (id.to_string(), token.to_string(), env.to_string());
    s.db.call(move |c| {
        devices::insert(c, &id, &format!("dev-{id}"), "Phone", now_unix())?;
        devices::update(c, &id, Some(&token), Some(&env), Some(hide))?;
        Ok(())
    })
    .await
    .unwrap();
}

fn note() -> Note {
    Note {
        thrid: 4242,
        from: "Ada Lovelace".into(),
        subject: "Engine notes".into(),
    }
}

fn apns_with(der: &[u8]) -> Apns {
    Apns::new(der, "KEYID12345", "TEAMID6789", "com.kaihuman.mail").unwrap()
}

#[tokio::test]
async fn request_shape_jwt_and_payload() {
    let (base, seen) = fake_apns().await;
    let s = state();
    let (der, public) = test_key();
    let apns = apns_with(&der);
    add_device(&s, "h1", "ok-token-1", "sandbox", false).await;
    let before = now_unix();

    let results = apns::push_devices(&s, &apns, &note(), Some(&base)).await;
    assert_eq!(results.len(), 1);
    assert!(results[0].ok, "{results:?}");
    assert_eq!(results[0].status, Some(200));

    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 1);
    let (version, path, h, body) = &seen[0];
    assert_eq!(*version, Version::HTTP_2, "APNs is HTTP/2 only");
    assert_eq!(path, "/3/device/ok-token-1");
    assert_eq!(h["apns-topic"], "com.kaihuman.mail");
    assert_eq!(h["apns-push-type"], "alert");
    assert_eq!(h["apns-priority"], "10");

    let auth = h["authorization"].to_str().unwrap();
    let jwt = auth.strip_prefix("bearer ").expect(auth);
    let parts: Vec<&str> = jwt.split('.').collect();
    assert_eq!(parts.len(), 3);
    let header: serde_json::Value =
        serde_json::from_slice(&b64url_decode(parts[0]).unwrap()).unwrap();
    assert_eq!(header["alg"], "ES256");
    assert_eq!(header["kid"], "KEYID12345");
    let claims: serde_json::Value =
        serde_json::from_slice(&b64url_decode(parts[1]).unwrap()).unwrap();
    assert_eq!(claims["iss"], "TEAMID6789");
    let iat = claims["iat"].as_i64().unwrap();
    assert!(iat >= before && iat <= now_unix());
    let sig = b64url_decode(parts[2]).unwrap();
    assert_eq!(sig.len(), 64);
    UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, &public)
        .verify(format!("{}.{}", parts[0], parts[1]).as_bytes(), &sig)
        .expect("ES256 signature verifies");

    let p: serde_json::Value = serde_json::from_slice(body).unwrap();
    let badge =
        s.db.call(|c| email_server::db::zero::badge_count(c))
            .await
            .unwrap();
    assert_eq!(
        p,
        serde_json::json!({
            "aps": {
                "alert": {"title": "Ada Lovelace", "body": "Engine notes"},
                "badge": badge,
                "thread-id": "4242"
            },
            "thrid": "4242"
        })
    );
    drop(seen);

    let rows = s.db.call(|c| devices::list(c, now_unix())).await.unwrap();
    assert!(rows[0].last_push_at.is_some());
    assert_eq!(rows[0].last_push_error, None);
}

#[tokio::test]
async fn hide_content_sends_new_mail_only() {
    let (base, seen) = fake_apns().await;
    let s = state();
    let (der, _) = test_key();
    add_device(&s, "h1", "ok-hidden", "production", true).await;
    apns::push_devices(&s, &apns_with(&der), &note(), Some(&base)).await;
    let seen = seen.lock().unwrap();
    let p: serde_json::Value = serde_json::from_slice(&seen[0].3).unwrap();
    assert_eq!(p["aps"]["alert"], serde_json::json!({"title": "New mail"}));
    let text = p.to_string();
    assert!(!text.contains("Ada") && !text.contains("Engine"), "{text}");
    assert_eq!(p["thrid"], "4242");
}

#[tokio::test]
async fn status_handling_drops_gone_tokens_and_records_errors() {
    let (base, _) = fake_apns().await;
    let s = state();
    let (der, _) = test_key();
    let apns = apns_with(&der);
    for (id, tok) in [
        ("a", "ok-a"),
        ("b", "gone-b"),
        ("c", "bad-c"),
        ("d", "topic-d"),
        ("e", "auth-e"),
    ] {
        add_device(&s, id, tok, "sandbox", false).await;
    }
    // An old error on the healthy device is cleared by its 200.
    s.db.call(|c| devices::mark_push(c, "a", 1, Some("old")))
        .await
        .unwrap();

    let results = apns::push_devices(&s, &apns, &note(), Some(&base)).await;
    assert_eq!(results.len(), 5);
    assert_eq!(results.iter().filter(|r| r.ok).count(), 1);

    let targets = s.db.call(|c| devices::push_targets(c)).await.unwrap();
    let mut left: Vec<String> = targets.into_iter().map(|t| t.id_hash).collect();
    left.sort();
    assert_eq!(
        left,
        ["a", "c", "d", "e"],
        "only 410 drops the token; 400 BadDeviceToken keeps it with a reason"
    );

    let rows = s.db.call(|c| devices::list(c, now_unix())).await.unwrap();
    let err = |id: &str| {
        rows.iter()
            .find(|r| r.id_hash == id)
            .unwrap()
            .last_push_error
            .clone()
    };
    assert_eq!(err("a"), None);
    assert_eq!(err("c").as_deref(), Some("BadDeviceToken"));
    assert_eq!(err("d").as_deref(), Some("BadTopic"));
    assert_eq!(err("e").as_deref(), Some("InvalidProviderToken"));
    // Devices stay paired when the token goes.
    assert_eq!(rows.len(), 5);
}

#[tokio::test]
async fn key_text_accepts_pem_and_base64_der() {
    let (der, _) = test_key();
    let b64 = b64url_encode(&der).replace('-', "+").replace('_', "/");
    let mut pem = String::from("-----BEGIN PRIVATE KEY-----\n");
    for chunk in b64.as_bytes().chunks(64) {
        pem.push_str(std::str::from_utf8(chunk).unwrap());
        pem.push('\n');
    }
    pem.push_str("-----END PRIVATE KEY-----\n");
    assert_eq!(apns::parse_key(&pem).unwrap(), der);
    assert_eq!(apns::parse_key(&b64).unwrap(), der);
    assert!(apns::parse_key("not a key!").is_none());
    assert!(Apns::new(b"junk", "K", "T", "x").is_none());
}

#[tokio::test]
async fn badge_only_push_is_quiet_and_counts_screener_and_needs_answer() {
    let (base, seen) = fake_apns().await;
    let s = state();
    let (der, _) = test_key();
    add_device(&s, "h1", "ok-badge", "production", false).await;
    s.db.call(|c| {
        use email_server::db::threads::{Container, NewMessage, upsert_message};
        for (i, cont) in [Container::Screener, Container::NeedsAnswer, Container::Feed]
            .into_iter()
            .enumerate()
        {
            let i = i as i64;
            let m = NewMessage {
                gm_msgid: i + 1,
                gm_thrid: 100 + i,
                imap_uid: i as u32 + 1,
                message_id_header: format!("<{i}@t>"),
                from_addr: "a@x.com".into(),
                subject: "s".into(),
                received_at: i,
                ..Default::default()
            };
            upsert_message(c, &m, cont)?;
        }
        // Flagged elsewhere: counts for "needs you", not for the badge.
        c.execute(
            "UPDATE threads SET needs_action = 1 WHERE gm_thrid = 102",
            [],
        )?;
        Ok(())
    })
    .await
    .unwrap();
    let n =
        s.db.call(|c| email_server::db::zero::badge_count(c))
            .await
            .unwrap();
    assert_eq!(n, 2);

    let r = apns::push_badge(&s, &apns_with(&der), n, Some(&base)).await;
    assert!(r[0].ok, "{r:?}");
    let seen = seen.lock().unwrap();
    let (_, path, h, body) = &seen[0];
    assert_eq!(path, "/3/device/ok-badge");
    assert_eq!(h["apns-push-type"], "alert");
    assert_eq!(h["apns-priority"], "5");
    let p: serde_json::Value = serde_json::from_slice(body).unwrap();
    assert_eq!(p, serde_json::json!({"aps": {"badge": 2}}));
}
