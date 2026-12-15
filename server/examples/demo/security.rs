//! `/security` seed for mock mode: two passkeys, a password, two paired phones, three sessions (the mock's own
//! is `web::mock::SESSION_ID`). `DEMO_STEPUP=1` starts with changes confirmed (10 min);
//! otherwise the page shows "Confirm with passkey". No real key material.

use email_server::db::{Db, auth, devices, now_unix};
use email_server::web::mock::SESSION_ID;

pub fn seed(db: &Db) -> anyhow::Result<()> {
    let now = now_unix();
    let stepup = if std::env::var("DEMO_STEPUP").is_ok_and(|v| v == "1") {
        now + 600
    } else {
        0
    };
    db.with_conn(|c| {
        auth::insert_passkey(
            c,
            "demo-cred-laptop",
            b"demo",
            -7,
            0,
            "MacBook (Touch ID)",
            now - 86_400 * 41,
        )?;
        auth::update_passkey_use(c, "demo-cred-laptop", 12, now - 3_600)?;
        auth::insert_passkey(
            c,
            "demo-cred-phone",
            b"demo",
            -7,
            0,
            "iPhone",
            now - 86_400 * 12,
        )?;
        // Placeholder value: only its presence is read by `/security`.
        auth::kv_set(c, "password_hash", "demo")?;
        let life = 86_400 * 30;
        auth::insert_session(
            c,
            SESSION_ID,
            now - 7_200,
            now + life,
            "passkey+password",
            stepup,
            "full",
        )?;
        auth::insert_session(
            c,
            "demo-session-phone",
            now - 86_400 * 3,
            now + life,
            "passkey",
            0,
            "full",
        )?;
        auth::insert_session(
            c,
            "demo-session-token",
            now - 86_400 * 9,
            now + life,
            "token",
            0,
            "full",
        )?;
        auth::touch_session(c, "demo-session-phone", now - 1_800)?;
        auth::touch_session(c, "demo-session-token", now - 86_400 * 2)?;
        seed_agents(c, now)?;
        // Two paired phones (fake hashes, no usable token).
        devices::insert(
            c,
            "demo-device-iphone",
            "d3m0iph0ne17",
            "iPhone 17",
            now - 86_400 * 20,
        )?;
        devices::update(
            c,
            "demo-device-iphone",
            Some("ab12cd34"),
            Some("production"),
            None,
        )?;
        devices::mark_push(c, "demo-device-iphone", now - 900, None)?;
        devices::lookup(c, "demo-device-iphone", now - 600)?;
        devices::insert(
            c,
            "demo-device-ipad",
            "d3m0ipad0001",
            "iPad",
            now - 86_400 * 6,
        )?;
        devices::update(
            c,
            "demo-device-ipad",
            Some("ef56"),
            Some("sandbox"),
            Some(true),
        )?;
        devices::mark_push(c, "demo-device-ipad", now - 3_600, Some("BadDeviceToken"))?;
        Ok(())
    })?;
    Ok(())
}

/// One client, one grant and 30 audit rows over three days for `/security/agents`.
fn seed_agents(c: &rusqlite::Connection, now: i64) -> email_server::db::DbResult<()> {
    use email_server::agent::{audit, clients};
    use email_server::db::agent_auth::{self as store, GrantRow};
    let (client, _secret) = clients::create(
        c,
        "Claude (demo)",
        &[clients::CLAUDE_AI.to_string()],
        "anthropic",
        now - 86_400 * 3,
    )?;
    store::insert_grant(
        c,
        &GrantRow {
            id: "demo0grant00001".into(),
            client_id: Some(client.id),
            personal: false,
            name: "Claude (demo)".into(),
            scopes: "mail.search mail.read".into(),
            net: "anthropic".into(),
            created_at: now - 86_400 * 3,
            expires_at: now + 86_400 * 7,
            last_used_at: Some(now - 600),
            revoked_at: None,
            suspended_at: None,
        },
    )?;
    let events = [
        "token",
        "search_mail",
        "get_thread",
        "search_mail",
        "refresh",
    ];
    for i in 0..30_i64 {
        let at = now - 86_400 * 3 + i * (86_400 * 3 / 30);
        let event = events[(i % 5) as usize];
        audit::event(c, "demo0grant00001", event, "ok", at)?;
    }
    Ok(())
}
