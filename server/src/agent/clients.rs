//! Pre-registered confidential OAuth clients (plan 1.2 item 3): id + secret, exact redirect
//! list from a fixed set, pairing window ("Connect", 10 min, one consent per press).

use rusqlite::Connection;

use super::tokens;
use crate::db::DbResult;
use crate::db::agent_auth::{self as store, ClientRow};

pub const CLAUDE_AI: &str = "https://claude.ai/api/mcp/auth_callback";
pub const CLAUDE_COM: &str = "https://claude.com/api/mcp/auth_callback";
pub const WINDOW_SECS: i64 = 600;

/// `http://localhost:<port>/callback` for a fixed port (Claude Code `--callback-port`).
pub fn localhost(port: u16) -> String {
    format!("http://localhost:{port}/callback")
}

/// One of the redirect shapes a client may register.
pub fn redirect_allowed(r: &str) -> bool {
    if r == CLAUDE_AI || r == CLAUDE_COM {
        return true;
    }
    r.strip_prefix("http://localhost:")
        .and_then(|rest| rest.strip_suffix("/callback"))
        .is_some_and(|p| {
            !p.is_empty()
                && p.len() <= 5
                && p.bytes().all(|b| b.is_ascii_digit())
                && !p.starts_with('0')
                && p.parse::<u16>().is_ok_and(|n| n >= 1024)
        })
}

/// Create a client; returns the row and the raw secret (shown once).
pub fn create(
    c: &Connection,
    name: &str,
    redirects: &[String],
    net: &str,
    now: i64,
) -> DbResult<(ClientRow, String)> {
    let secret = tokens::new_raw("kms_");
    let row = ClientRow {
        id: format!("kmc_{}", tokens::new_id()),
        name: name.trim().chars().take(64).collect(),
        secret_hash: tokens::hash(&secret),
        redirects: redirects.to_vec(),
        net: net.to_string(),
        created_at: now,
        connect_until: 0,
        disabled: false,
    };
    store::insert_client(c, &row)?;
    Ok((row, secret))
}

/// Constant-time check of a presented secret against the stored hash.
pub fn secret_ok(row: &ClientRow, presented: &str) -> bool {
    tokens::ct_eq(&tokens::hash(presented), &row.secret_hash)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redirect_shapes() {
        assert!(redirect_allowed(CLAUDE_AI));
        assert!(redirect_allowed(CLAUDE_COM));
        assert!(redirect_allowed("http://localhost:33418/callback"));
        for bad in [
            "http://localhost/callback",
            "http://localhost:80/callback",
            "http://localhost:0033418/callback",
            "http://localhost:99999/callback",
            "http://127.0.0.1:33418/callback",
            "http://localhost:33418/callback/",
            "https://claude.ai/api/mcp/auth_callback/",
            "https://evil.example/cb",
        ] {
            assert!(!redirect_allowed(bad), "{bad}");
        }
    }
}
