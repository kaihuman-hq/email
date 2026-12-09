//! `push_all` against a local fake push service (plain HTTP on 127.0.0.1, which `endpoint_allowed`
//! already accepts for tests and mocks, so production code needs no test seam): request shape,
//! VAPID JWT + ES256 signature, and subscription cleanup by status.

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::extract::Request;
use axum::http::{HeaderMap, Method, StatusCode};
use axum::routing::any;
use email_server::config::Config;
use email_server::db::push::{self as store, Subscription};
use email_server::db::{Db, now_unix};
use email_server::push::{audience, b64url_decode, push_all, push_report, vapid};
use email_server::sender::SenderRegistry;
use email_server::web::AppState;
use ring::signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey};
use tokio::sync::{broadcast, mpsc};

type Seen = Arc<Mutex<Vec<(Method, HeaderMap, Bytes)>>>;

/// Serves `/<status>` with that status and records every request.
async fn fake_service() -> (String, Seen) {
    let seen: Seen = Arc::default();
    let log = seen.clone();
    let app = Router::new().fallback(any(move |req: Request| {
        let log = log.clone();
        async move {
            let status = req
                .uri()
                .path()
                .trim_start_matches('/')
                .parse()
                .unwrap_or(500);
            let (parts, body) = req.into_parts();
            let body = axum::body::to_bytes(body, 1 << 16)
                .await
                .unwrap_or_default();
            log.lock()
                .unwrap()
                .push((parts.method, parts.headers, body));
            StatusCode::from_u16(status).unwrap()
        }
    }));
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    (base, seen)
}

fn state(subject: &str) -> AppState {
    let sub = if subject.is_empty() {
        String::new()
    } else {
        format!("[push]\nsubject = \"{subject}\"\n")
    };
    let toml =
        format!("[server]\nauth_token_env = \"PATH\"\n[gmail]\nusername = \"me@gmail.com\"\n{sub}");
    let cfg = Arc::new(Config::from_toml_str(&toml).unwrap());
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

async fn subscribe(s: &AppState, endpoint: &str) {
    let sub = Subscription {
        endpoint: endpoint.into(),
        p256dh: "p".into(),
        auth: "a".into(),
    };
    s.db.call(move |c| store::upsert_subscription(c, &sub, 1))
        .await
        .unwrap();
}

async fn count(s: &AppState) -> i64 {
    s.db.call(|c| store::count_subscriptions(c)).await.unwrap()
}

#[tokio::test]
async fn request_shape_and_vapid_jwt_verify() {
    let (base, seen) = fake_service().await;
    let s = state("mailto:ops@example.test");
    let endpoint = format!("{base}/201");
    subscribe(&s, &endpoint).await;
    let before = now_unix();

    let (ok, errors) = push_all(&s).await;
    assert_eq!((ok, errors.len()), (1, 0), "{errors:?}");

    let app_key = vapid(&s).await.unwrap().public_key();
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    let (method, h, body) = &seen[0];
    assert_eq!(method, Method::POST);
    assert!(body.is_empty());
    assert_eq!(h["content-length"], "0");
    assert!(h["ttl"].to_str().unwrap().parse::<u64>().unwrap() > 0);
    assert_eq!(h["urgency"], "high");

    let auth = h["authorization"].to_str().unwrap();
    let rest = auth.strip_prefix("vapid t=").expect(auth);
    let (jwt, k) = rest.split_once(", k=").expect(auth);
    // `k` is the key the app hands to browsers (`/notify/settings` uses the same `vapid()`).
    assert_eq!(k, app_key);
    let pubkey = b64url_decode(k).unwrap();
    assert_eq!((pubkey.len(), pubkey[0]), (65, 4));

    let parts: Vec<&str> = jwt.split('.').collect();
    assert_eq!(parts.len(), 3);
    let header: serde_json::Value =
        serde_json::from_slice(&b64url_decode(parts[0]).unwrap()).unwrap();
    assert_eq!(header["typ"], "JWT");
    assert_eq!(header["alg"], "ES256");
    let claims: serde_json::Value =
        serde_json::from_slice(&b64url_decode(parts[1]).unwrap()).unwrap();
    assert_eq!(claims["aud"], audience(&endpoint).unwrap());
    assert_eq!(claims["aud"], base);
    assert_eq!(claims["sub"], "mailto:ops@example.test");
    let exp = claims["exp"].as_i64().unwrap();
    assert!(exp > now_unix(), "exp in the future");
    assert!(exp <= before + 24 * 3600 + 5, "exp within 24 h");
    let sig = b64url_decode(parts[2]).unwrap();
    assert_eq!(sig.len(), 64);
    UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, &pubkey)
        .verify(format!("{}.{}", parts[0], parts[1]).as_bytes(), &sig)
        .expect("ES256 signature verifies");
    drop(seen);
}

#[tokio::test]
async fn default_subject_is_mailto_gmail() {
    let (base, seen) = fake_service().await;
    let s = state("");
    subscribe(&s, &format!("{base}/201")).await;
    push_all(&s).await;
    let seen = seen.lock().unwrap();
    let auth = seen[0].1["authorization"].to_str().unwrap().to_string();
    let jwt = auth["vapid t=".len()..].split(',').next().unwrap();
    let claims: serde_json::Value =
        serde_json::from_slice(&b64url_decode(jwt.split('.').nth(1).unwrap()).unwrap()).unwrap();
    assert_eq!(claims["sub"], "mailto:me@gmail.com");
}

#[tokio::test]
async fn gone_subscriptions_are_removed_others_kept() {
    let (base, seen) = fake_service().await;
    let s = state("");
    for code in [201, 404, 410, 429, 500, 503] {
        subscribe(&s, &format!("{base}/{code}")).await;
    }
    let (ok, errors) = push_all(&s).await;
    assert_eq!(ok, 1);
    assert_eq!(errors.len(), 5, "{errors:?}");
    assert_eq!(seen.lock().unwrap().len(), 6);

    let mut left: Vec<String> =
        s.db.call(|c| store::list_subscriptions(c))
            .await
            .unwrap()
            .into_iter()
            .map(|x| x.endpoint.rsplit('/').next().unwrap().to_string())
            .collect();
    left.sort();
    assert_eq!(left, ["201", "429", "500", "503"]);
    assert_eq!(count(&s).await, 4);
}

/// fix3: `/notify/test` reports each device's push service host and HTTP status (bell diagnostics).
#[tokio::test]
async fn report_names_service_and_status_per_device() {
    let (base, _) = fake_service().await;
    let s = state("");
    let r = push_report(&s).await;
    assert!(r.enabled);
    assert!(r.devices.is_empty());
    for code in [201, 410] {
        subscribe(&s, &format!("{base}/{code}")).await;
    }
    let r = push_report(&s).await;
    let mut got: Vec<(String, Option<u16>, bool)> = r
        .devices
        .iter()
        .map(|d| (d.service.clone(), d.status, d.ok))
        .collect();
    got.sort_by_key(|g| g.1);
    assert_eq!(
        got,
        [
            ("127.0.0.1".to_string(), Some(201), true),
            ("127.0.0.1".to_string(), Some(410), false)
        ]
    );
    assert!(r.error.is_none());
    // 410 drops the subscription, as `push_all` does.
    assert_eq!(count(&s).await, 1);
    let json = serde_json::to_value(&r).unwrap();
    assert_eq!(json["devices"][0]["service"], "127.0.0.1");
}
