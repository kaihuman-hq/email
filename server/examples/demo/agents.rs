//! `DEMO_AGENT=1` (mock mode only): turns `[agent]` on and seeds a personal token with a FIXED
//! test value, so `email-agent` and `web/e2e/agents.mjs` run against the demo. Fake data, loopback
//! only (mock mode refuses other addresses); never use this token anywhere else.

use email_server::agent::tokens;
use email_server::db::agent_auth::{self as store, GrantRow, TokenRow};
use email_server::db::{Db, now_unix};

/// The fixed test token (looks like a real one, is public in the repository).
pub const TOKEN: &str = "kmp_demo-agent-test-token-0000000000000000000000";
pub const GRANT: &str = "de30a9e470000001";

pub fn on() -> bool {
    std::env::var("DEMO_AGENT").is_ok_and(|v| v == "1")
}

pub fn seed(db: &Db) -> anyhow::Result<()> {
    let now = now_unix();
    db.with_conn(|c| {
        store::insert_grant(
            c,
            &GrantRow {
                id: GRANT.into(),
                client_id: None,
                personal: true,
                name: "email-agent (demo)".into(),
                scopes: tokens::scopes_str(&tokens::PERSONAL_SCOPES),
                net: "any".into(),
                created_at: now,
                expires_at: now + 86_400 * 30,
                last_used_at: None,
                revoked_at: None,
                suspended_at: None,
            },
        )?;
        store::insert_token(
            c,
            &TokenRow {
                hash: tokens::hash(TOKEN),
                grant_id: GRANT.into(),
                kind: "p".into(),
                expires_at: now + 86_400 * 30,
                parent_hash: None,
                used_at: None,
            },
        )?;
        Ok(())
    })?;
    Ok(())
}
