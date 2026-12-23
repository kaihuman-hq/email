//! Agent tokens (plan 2.3, r2 D4): opaque 32-byte values, only SHA-256 stored; code exchange,
//! refresh rotation with a 30 s lost-answer leeway, bearer lookup, personal tokens.
//! Pure on a connection with the clock passed in; the HTTP layer is `agent::oauth`.

use ring::rand::{SecureRandom, SystemRandom};
use rusqlite::Connection;

use super::contract::Scope;
use crate::db::DbResult;
use crate::db::agent_auth::{self as store, CodeUse, GrantRow, TokenRow};

pub const ACCESS_SECS: i64 = 600;
pub const REFRESH_IDLE_SECS: i64 = 7 * 86_400;
pub const CODE_SECS: i64 = 60;
pub const LEEWAY_SECS: i64 = 30;
/// Longest life of a personal token (days).
pub const PERSONAL_MAX_DAYS: i64 = 7;

/// Scopes a personal token may hold (never `send.request` / `organize.write`).
pub const PERSONAL_SCOPES: [Scope; 5] = [
    Scope::MailSearch,
    Scope::MailRead,
    Scope::ContactsRead,
    Scope::CalendarRead,
    Scope::DraftsWrite,
];

pub const ALL_SCOPES: [Scope; 7] = [
    Scope::MailSearch,
    Scope::MailRead,
    Scope::ContactsRead,
    Scope::CalendarRead,
    Scope::DraftsWrite,
    Scope::SendRequest,
    Scope::OrganizeWrite,
];

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn random(n: usize) -> Vec<u8> {
    let mut b = vec![0u8; n];
    SystemRandom::new()
        .fill(&mut b)
        .expect("system randomness unavailable");
    b
}

/// `prefix` + 64 hex chars (32 random bytes).
pub fn new_raw(prefix: &str) -> String {
    format!("{prefix}{}", hex(&random(32)))
}

/// 16 hex chars (grant ids, client ids).
pub fn new_id() -> String {
    hex(&random(8))
}

/// Lowercase hex SHA-256: the stored form of every secret-like value.
pub fn hash(raw: &str) -> String {
    crate::web::session::hash_id(raw)
}

/// PKCE S256 challenge of a verifier.
pub fn s256(verifier: &str) -> String {
    crate::push::b64url_encode(
        ring::digest::digest(&ring::digest::SHA256, verifier.as_bytes()).as_ref(),
    )
}

/// Constant-time string equality (HMAC both sides; ring compares the tags in constant time).
pub fn ct_eq(a: &str, b: &str) -> bool {
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, b"agent-ct-eq");
    let tag = ring::hmac::sign(&key, b.as_bytes());
    ring::hmac::verify(&key, a.as_bytes(), tag.as_ref()).is_ok()
}

/// RFC 7636: 43-128 chars of `[A-Za-z0-9-._~]`, and its S256 equals the challenge.
pub fn pkce_ok(verifier: &str, challenge: &str) -> bool {
    let shape = (43..=128).contains(&verifier.len())
        && verifier
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'));
    shape && ct_eq(&s256(verifier), challenge)
}

pub fn scopes_str(s: &[Scope]) -> String {
    s.iter().map(|s| s.name()).collect::<Vec<_>>().join(" ")
}

/// Known scopes of a stored / requested list (unknown names are dropped).
pub fn parse_scopes(s: &str) -> Vec<Scope> {
    let mut out: Vec<Scope> = Vec::new();
    for p in s.split_ascii_whitespace() {
        if let Some(sc) = Scope::parse(p)
            && !out.contains(&sc)
        {
            out.push(sc);
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pair {
    pub access: String,
    pub refresh: String,
    pub expires_in: i64,
    pub scopes: Vec<Scope>,
    pub grant_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    InvalidGrant,
    InvalidScope,
    /// A code or refresh token came back after its use: the grant is revoked now.
    Reuse {
        grant_id: String,
    },
}

/// New access + refresh pair for a live grant. `parent`: the refresh token it replaces.
fn issue_pair(c: &Connection, g: &GrantRow, parent: Option<&str>, now: i64) -> DbResult<Pair> {
    let access = new_raw("kma_");
    let refresh = new_raw("kmr_");
    let rhash = hash(&refresh);
    store::insert_token(
        c,
        &TokenRow {
            hash: rhash.clone(),
            grant_id: g.id.clone(),
            kind: "r".into(),
            expires_at: (now + REFRESH_IDLE_SECS).min(g.expires_at),
            parent_hash: parent.map(str::to_owned),
            used_at: None,
        },
    )?;
    let exp = (now + ACCESS_SECS).min(g.expires_at);
    store::insert_token(
        c,
        &TokenRow {
            hash: hash(&access),
            grant_id: g.id.clone(),
            kind: "a".into(),
            expires_at: exp,
            parent_hash: Some(rhash),
            used_at: None,
        },
    )?;
    Ok(Pair {
        access,
        refresh,
        expires_in: exp - now,
        scopes: parse_scopes(&g.scopes),
        grant_id: g.id.clone(),
    })
}

fn revoke(c: &Connection, grant_id: &str, now: i64) -> DbResult<Refused> {
    store::revoke_grant(c, grant_id, now)?;
    Ok(Refused::Reuse {
        grant_id: grant_id.to_string(),
    })
}

/// `authorization_code` grant. The code is spent on any attempt; a second use revokes its grant.
/// `resource`: when given it must equal the bound one.
pub fn exchange_code(
    c: &Connection,
    client_id: &str,
    code: &str,
    verifier: &str,
    redirect_uri: &str,
    resource: Option<&str>,
    now: i64,
) -> DbResult<Result<Pair, Refused>> {
    let row = match store::use_code(c, &hash(code), client_id, now)? {
        CodeUse::Missing => return Ok(Err(Refused::InvalidGrant)),
        CodeUse::Reused(row) => return Ok(Err(revoke(c, &row.grant_id, now)?)),
        CodeUse::Fresh(row) => row,
    };
    let ok = row.client_id == client_id
        && row.redirect_uri == redirect_uri
        && resource.is_none_or(|r| r == row.resource)
        && now < row.expires_at
        && pkce_ok(verifier, &row.challenge);
    if !ok {
        return Ok(Err(Refused::InvalidGrant));
    }
    match store::get_grant(c, &row.grant_id)? {
        Some(g) if g.live(now) && g.client_id.as_deref() == Some(client_id) => {
            Ok(Ok(issue_pair(c, &g, None, now)?))
        }
        _ => Ok(Err(Refused::InvalidGrant)),
    }
}

/// `refresh_token` grant (plan 2.3). `scope`: may only shrink the grant's scopes (the grant
/// keeps the narrower set).
pub fn refresh(
    c: &Connection,
    client_id: &str,
    raw: &str,
    scope: Option<&[Scope]>,
    now: i64,
) -> DbResult<Result<Pair, Refused>> {
    let h = hash(raw);
    let Some(tok) = store::get_token(c, &h)?.filter(|t| t.kind == "r") else {
        return Ok(Err(Refused::InvalidGrant));
    };
    let Some(g) = store::get_grant(c, &tok.grant_id)? else {
        return Ok(Err(Refused::InvalidGrant));
    };
    // A suspended grant gets no new tokens (refused before rotation: the token is kept).
    if g.client_id.as_deref() != Some(client_id) || !g.live(now) || g.suspended_at.is_some() {
        return Ok(Err(Refused::InvalidGrant));
    }
    if let Some(want) = scope {
        let have = parse_scopes(&g.scopes);
        if want.is_empty() || want.iter().any(|s| !have.contains(s)) {
            return Ok(Err(Refused::InvalidScope));
        }
    }
    if let Some(used) = tok.used_at {
        // Lost-answer leeway: one S2, only while S1 is untouched.
        let kids = store::refresh_children(c, &h)?;
        let leeway = now - used <= LEEWAY_SECS && kids.len() == 1 && kids[0].used_at.is_none();
        if !leeway {
            return Ok(Err(revoke(c, &g.id, now)?));
        }
    } else {
        if tok.expires_at <= now {
            return Ok(Err(Refused::InvalidGrant));
        }
        store::mark_used(c, &h, now)?;
        // First refresh of S1 or S2 kills the other.
        if let Some(parent) = tok.parent_hash.as_deref() {
            for sib in store::refresh_children(c, parent)? {
                if sib.hash != h {
                    store::kill_pair(c, &sib.hash, now)?;
                }
            }
        }
    }
    let g = match scope {
        Some(want) => {
            let s = scopes_str(want);
            store::set_grant_scopes(c, &g.id, &s)?;
            GrantRow { scopes: s, ..g }
        }
        None => g,
    };
    Ok(Ok(issue_pair(c, &g, Some(&h), now)?))
}

/// The grant behind an access or personal token that has not expired, if its grant is live.
/// Suspension is not checked here (the caller answers it).
pub fn lookup_bearer(c: &Connection, raw: &str, now: i64) -> DbResult<Option<GrantRow>> {
    let Some(tok) = store::get_token(c, &hash(raw))? else {
        return Ok(None);
    };
    if !matches!(tok.kind.as_str(), "a" | "p") || tok.expires_at <= now {
        return Ok(None);
    }
    Ok(store::get_grant(c, &tok.grant_id)?.filter(|g| g.live(now)))
}

/// Personal token (r2 D4): read scopes + `drafts.write` only, life 1-7 days, network
/// `anthropic` or an owner allow list (`net::parse_list`; never `any`). Returns
/// `(grant id, raw token)`; the token is shown once.
pub fn create_personal(
    c: &Connection,
    name: &str,
    scopes: &[Scope],
    net: &str,
    days: i64,
    now: i64,
) -> DbResult<Result<(String, String), &'static str>> {
    if scopes.is_empty() || scopes.iter().any(|s| !PERSONAL_SCOPES.contains(s)) {
        return Ok(Err("scope"));
    }
    if !(1..=PERSONAL_MAX_DAYS).contains(&days) {
        return Ok(Err("life"));
    }
    let list_ok = super::net::list_entries(net)
        .is_some_and(|l| super::net::parse_list(&l.join(",")).is_ok_and(|norm| norm == net));
    if net != super::net::ANTHROPIC && !list_ok {
        return Ok(Err("net"));
    }
    let name: String = name.trim().chars().take(64).collect();
    if name.is_empty() {
        return Ok(Err("name"));
    }
    let g = GrantRow {
        id: new_id(),
        client_id: None,
        personal: true,
        name,
        scopes: scopes_str(scopes),
        net: net.to_string(),
        created_at: now,
        expires_at: now + days * 86_400,
        last_used_at: None,
        revoked_at: None,
        suspended_at: None,
    };
    store::insert_grant(c, &g)?;
    let raw = new_raw("kmp_");
    store::insert_token(
        c,
        &TokenRow {
            hash: hash(&raw),
            grant_id: g.id.clone(),
            kind: "p".into(),
            expires_at: g.expires_at,
            parent_hash: None,
            used_at: None,
        },
    )?;
    Ok(Ok((g.id, raw)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_shape_and_value() {
        let v = "a".repeat(43);
        assert!(pkce_ok(&v, &s256(&v)));
        assert!(!pkce_ok(&"a".repeat(42), &s256(&"a".repeat(42))));
        assert!(!pkce_ok(&"a".repeat(129), &s256(&"a".repeat(129))));
        let bad = format!("{}{}", "a".repeat(42), "+");
        assert!(!pkce_ok(&bad, &s256(&bad)));
        assert!(!pkce_ok(&v, &v), "plain is not S256");
        // RFC 7636 appendix B.
        assert_eq!(
            s256("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn scope_lists() {
        assert_eq!(
            parse_scopes("mail.read bogus mail.read offline_access mail.search"),
            vec![Scope::MailRead, Scope::MailSearch]
        );
        for s in ALL_SCOPES {
            assert_eq!(Scope::parse(s.name()), Some(s));
        }
    }
}
