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
