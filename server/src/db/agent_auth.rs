//! Storage of the agent OAuth server (migration 044). SQL only; the rules live in
//! `agent::{tokens,oauth,clients}`. Every secret-like value is stored as a SHA-256 hash.

use rusqlite::{Connection, OptionalExtension, Row, params};

use super::DbResult;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientRow {
    pub id: String,
    pub name: String,
    pub secret_hash: String,
    pub redirects: Vec<String>,
    pub net: String,
    pub created_at: i64,
    pub connect_until: i64,
    pub disabled: bool,
}

const CLIENT_COLS: &str =
    "id, name, secret_hash, redirects, net, created_at, connect_until, disabled";

fn client(r: &Row) -> rusqlite::Result<ClientRow> {
    let redirects: String = r.get(3)?;
    Ok(ClientRow {
        id: r.get(0)?,
        name: r.get(1)?,
        secret_hash: r.get(2)?,
        redirects: serde_json::from_str(&redirects).unwrap_or_default(),
        net: r.get(4)?,
        created_at: r.get(5)?,
        connect_until: r.get(6)?,
        disabled: r.get::<_, i64>(7)? != 0,
    })
}

pub fn insert_client(c: &Connection, row: &ClientRow) -> DbResult<()> {
    c.execute(
        &format!(
            "INSERT INTO oauth_clients ({CLIENT_COLS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)"
        ),
        params![
            row.id,
            row.name,
            row.secret_hash,
            serde_json::to_string(&row.redirects)?,
            row.net,
            row.created_at,
            row.connect_until,
            i64::from(row.disabled)
        ],
    )?;
    Ok(())
}

pub fn get_client(c: &Connection, id: &str) -> DbResult<Option<ClientRow>> {
    Ok(c.query_row(
        &format!("SELECT {CLIENT_COLS} FROM oauth_clients WHERE id = ?1"),
        [id],
        client,
    )
    .optional()?)
}

pub fn list_clients(c: &Connection) -> DbResult<Vec<ClientRow>> {
    let mut st = c.prepare(&format!(
        "SELECT {CLIENT_COLS} FROM oauth_clients ORDER BY created_at DESC, id"
    ))?;
    let rows = st.query_map([], client)?.collect::<Result<_, _>>()?;
    Ok(rows)
}

/// Open (`until` in the future) or close (`0`) the pairing window of a live client.
pub fn set_connect_until(c: &Connection, id: &str, until: i64) -> DbResult<bool> {
    Ok(c.execute(
        "UPDATE oauth_clients SET connect_until = ?2 WHERE id = ?1 AND disabled = 0",
        params![id, until],
    )? > 0)
}

/// Use the pairing window once: true when it was open (it is closed now).
pub fn take_connect_window(c: &Connection, id: &str, now: i64) -> DbResult<bool> {
    Ok(c.execute(
        "UPDATE oauth_clients SET connect_until = 0
         WHERE id = ?1 AND disabled = 0 AND connect_until > ?2",
        params![id, now],
    )? > 0)
}

pub fn disable_client(c: &Connection, id: &str) -> DbResult<bool> {
    Ok(c.execute(
        "UPDATE oauth_clients SET disabled = 1, connect_until = 0 WHERE id = ?1",
        [id],
    )? > 0)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestRow {
    pub client_id: String,
    pub redirect_uri: String,
    pub scopes: String,
    pub challenge: String,
    pub state: String,
    pub resource: String,
    pub expires_at: i64,
    pub session_hash: Option<String>,
}

const REQ_COLS: &str =
    "client_id, redirect_uri, scopes, challenge, state, resource, expires_at, session_hash";

fn request(r: &Row) -> rusqlite::Result<RequestRow> {
    Ok(RequestRow {
        client_id: r.get(0)?,
        redirect_uri: r.get(1)?,
        scopes: r.get(2)?,
        challenge: r.get(3)?,
        state: r.get(4)?,
        resource: r.get(5)?,
        expires_at: r.get(6)?,
        session_hash: r.get(7)?,
    })
}

pub fn insert_request(c: &Connection, id_hash: &str, row: &RequestRow) -> DbResult<()> {
    c.execute(
        &format!(
            "INSERT INTO oauth_requests (id_hash, {REQ_COLS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"
        ),
        params![
            id_hash,
            row.client_id,
            row.redirect_uri,
            row.scopes,
            row.challenge,
            row.state,
            row.resource,
            row.expires_at,
            row.session_hash
        ],
    )?;
    Ok(())
}

/// A live request (not expired).
pub fn get_request(c: &Connection, id_hash: &str, now: i64) -> DbResult<Option<RequestRow>> {
    Ok(c.query_row(
        &format!("SELECT {REQ_COLS} FROM oauth_requests WHERE id_hash = ?1 AND expires_at > ?2"),
        params![id_hash, now],
        request,
    )
    .optional()?)
}

/// Bind an unbound request to a session. True when it is (now) bound to `session_hash`.
pub fn bind_request(c: &Connection, id_hash: &str, session_hash: &str) -> DbResult<bool> {
    c.execute(
        "UPDATE oauth_requests SET session_hash = ?2 WHERE id_hash = ?1 AND session_hash IS NULL",
        params![id_hash, session_hash],
    )?;
    Ok(c.query_row(
        "SELECT count(*) FROM oauth_requests WHERE id_hash = ?1 AND session_hash = ?2",
        params![id_hash, session_hash],
        |r| r.get::<_, i64>(0),
    )? > 0)
}

/// Remove and return a live request (single use).
pub fn take_request(c: &Connection, id_hash: &str, now: i64) -> DbResult<Option<RequestRow>> {
    let row = get_request(c, id_hash, now)?;
    c.execute("DELETE FROM oauth_requests WHERE id_hash = ?1", [id_hash])?;
    Ok(row)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeRow {
    pub grant_id: String,
    pub client_id: String,
    pub redirect_uri: String,
    pub challenge: String,
    pub resource: String,
    pub expires_at: i64,
    pub used_at: Option<i64>,
}

pub fn insert_code(c: &Connection, hash: &str, row: &CodeRow) -> DbResult<()> {
    c.execute(
        "INSERT INTO oauth_codes (hash, grant_id, client_id, redirect_uri, challenge, resource, expires_at, used_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL)",
        params![
            hash,
            row.grant_id,
            row.client_id,
            row.redirect_uri,
            row.challenge,
            row.resource,
            row.expires_at
        ],
    )?;
    Ok(())
}

pub enum CodeUse {
    Missing,
    /// First use: the row as it was.
    Fresh(CodeRow),
    /// Already used before.
    Reused(CodeRow),
}

/// Mark a code of `client_id` used (atomic) and say whether this was its first use. A code of
/// another client is `Missing` and stays unspent (RFC 9700: refuse, do not burn).
pub fn use_code(c: &Connection, hash: &str, client_id: &str, now: i64) -> DbResult<CodeUse> {
    let row = c
        .query_row(
            "SELECT grant_id, client_id, redirect_uri, challenge, resource, expires_at, used_at
             FROM oauth_codes WHERE hash = ?1 AND client_id = ?2",
            params![hash, client_id],
            |r| {
                Ok(CodeRow {
                    grant_id: r.get(0)?,
                    client_id: r.get(1)?,
                    redirect_uri: r.get(2)?,
                    challenge: r.get(3)?,
                    resource: r.get(4)?,
                    expires_at: r.get(5)?,
                    used_at: r.get(6)?,
                })
            },
        )
        .optional()?;
    let Some(row) = row else {
        return Ok(CodeUse::Missing);
    };
    let n = c.execute(
        "UPDATE oauth_codes SET used_at = ?2 WHERE hash = ?1 AND used_at IS NULL",
        params![hash, now],
    )?;
    Ok(if n > 0 {
        CodeUse::Fresh(row)
    } else {
        CodeUse::Reused(row)
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrantRow {
    pub id: String,
    pub client_id: Option<String>,
    pub personal: bool,
    pub name: String,
    pub scopes: String,
    pub net: String,
    pub created_at: i64,
    pub expires_at: i64,
    pub last_used_at: Option<i64>,
    pub revoked_at: Option<i64>,
    pub suspended_at: Option<i64>,
}

impl GrantRow {
    /// Not revoked and not past its end.
    pub fn live(&self, now: i64) -> bool {
        self.revoked_at.is_none() && self.expires_at > now
    }
}

const GRANT_COLS: &str = "id, client_id, personal, name, scopes, net, created_at, expires_at, last_used_at, revoked_at, suspended_at";

fn grant(r: &Row) -> rusqlite::Result<GrantRow> {
    Ok(GrantRow {
        id: r.get(0)?,
        client_id: r.get(1)?,
        personal: r.get::<_, i64>(2)? != 0,
        name: r.get(3)?,
        scopes: r.get(4)?,
        net: r.get(5)?,
        created_at: r.get(6)?,
        expires_at: r.get(7)?,
        last_used_at: r.get(8)?,
        revoked_at: r.get(9)?,
        suspended_at: r.get(10)?,
    })
}

pub fn insert_grant(c: &Connection, g: &GrantRow) -> DbResult<()> {
    c.execute(
        &format!(
            "INSERT INTO agent_grants ({GRANT_COLS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)"
        ),
        params![
            g.id,
            g.client_id,
            i64::from(g.personal),
            g.name,
            g.scopes,
            g.net,
            g.created_at,
            g.expires_at,
            g.last_used_at,
            g.revoked_at,
            g.suspended_at
        ],
    )?;
    Ok(())
}

pub fn get_grant(c: &Connection, id: &str) -> DbResult<Option<GrantRow>> {
    Ok(c.query_row(
        &format!("SELECT {GRANT_COLS} FROM agent_grants WHERE id = ?1"),
        [id],
        grant,
    )
    .optional()?)
}

/// Newest first, revoked ones included (the admin page shows them greyed).
pub fn list_grants(c: &Connection) -> DbResult<Vec<GrantRow>> {
    let mut st = c.prepare(&format!(
        "SELECT {GRANT_COLS} FROM agent_grants ORDER BY created_at DESC, id LIMIT 200"
    ))?;
    let rows = st.query_map([], grant)?.collect::<Result<_, _>>()?;
    Ok(rows)
}

/// Revoke a grant (final) and delete its tokens and codes. True when it was live.
pub fn revoke_grant(c: &Connection, id: &str, now: i64) -> DbResult<bool> {
    let n = c.execute(
        "UPDATE agent_grants SET revoked_at = ?2 WHERE id = ?1 AND revoked_at IS NULL",
        params![id, now],
    )?;
    c.execute("DELETE FROM agent_tokens WHERE grant_id = ?1", [id])?;
    c.execute("DELETE FROM oauth_codes WHERE grant_id = ?1", [id])?;
    Ok(n > 0)
}

/// Revoke every live grant of a client; returns their ids.
pub fn revoke_client_grants(c: &Connection, client_id: &str, now: i64) -> DbResult<Vec<String>> {
    let ids: Vec<String> = c
        .prepare("SELECT id FROM agent_grants WHERE client_id = ?1 AND revoked_at IS NULL")?
        .query_map([client_id], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    for id in &ids {
        revoke_grant(c, id, now)?;
    }
    Ok(ids)
}

/// Revoke every grant and delete every token, code and pending request.
pub fn revoke_all(c: &Connection, now: i64) -> DbResult<usize> {
    let n = c.execute(
        "UPDATE agent_grants SET revoked_at = ?1 WHERE revoked_at IS NULL",
        [now],
    )?;
    c.execute("DELETE FROM agent_tokens", [])?;
    c.execute("DELETE FROM oauth_codes", [])?;
    c.execute("DELETE FROM oauth_requests", [])?;
    close_windows(c)?;
    Ok(n)
}

/// Close every pairing window (revoke all, pause).
pub fn close_windows(c: &Connection) -> DbResult<()> {
    c.execute("UPDATE oauth_clients SET connect_until = 0", [])?;
    Ok(())
}

pub fn suspend_grant(c: &Connection, id: &str, now: i64) -> DbResult<bool> {
    Ok(c.execute(
        "UPDATE agent_grants SET suspended_at = ?2
         WHERE id = ?1 AND revoked_at IS NULL AND suspended_at IS NULL",
        params![id, now],
    )? > 0)
}

pub fn resume_grant(c: &Connection, id: &str) -> DbResult<bool> {
    Ok(c.execute(
        "UPDATE agent_grants SET suspended_at = NULL
         WHERE id = ?1 AND revoked_at IS NULL AND suspended_at IS NOT NULL",
        [id],
    )? > 0)
}

/// Record a use; returns true when this was the grant's first one.
pub fn touch_grant(c: &Connection, id: &str, now: i64) -> DbResult<bool> {
    let first = c.execute(
        "UPDATE agent_grants SET last_used_at = ?2 WHERE id = ?1 AND last_used_at IS NULL",
        params![id, now],
    )? > 0;
    if !first {
        c.execute(
            "UPDATE agent_grants SET last_used_at = ?2 WHERE id = ?1 AND last_used_at < ?2",
            params![id, now],
        )?;
    }
    Ok(first)
}

/// Record a call from `ip` for a grant; true when the grant had not been used from it before.
pub fn note_ip(c: &Connection, grant_id: &str, ip: &str, now: i64) -> DbResult<bool> {
    let new = c.execute(
        "INSERT OR IGNORE INTO agent_grant_ips (grant_id, ip, first_at, last_at) VALUES (?1, ?2, ?3, ?3)",
        params![grant_id, ip, now],
    )? > 0;
    if !new {
        c.execute(
            "UPDATE agent_grant_ips SET last_at = ?3 WHERE grant_id = ?1 AND ip = ?2 AND last_at < ?3",
            params![grant_id, ip, now],
        )?;
    }
    Ok(new)
}

/// Addresses a grant was used from, most recent first (at most `n`).
pub fn grant_ips(c: &Connection, grant_id: &str, n: usize) -> DbResult<Vec<String>> {
    let mut st = c.prepare(
        "SELECT ip FROM agent_grant_ips WHERE grant_id = ?1 ORDER BY last_at DESC, ip LIMIT ?2",
    )?;
    let rows = st
        .query_map(params![grant_id, n as i64], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

pub fn set_grant_scopes(c: &Connection, id: &str, scopes: &str) -> DbResult<()> {
    c.execute(
        "UPDATE agent_grants SET scopes = ?2 WHERE id = ?1",
        params![id, scopes],
    )?;
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenRow {
    pub hash: String,
    pub grant_id: String,
    pub kind: String,
    pub expires_at: i64,
    pub parent_hash: Option<String>,
    pub used_at: Option<i64>,
}

fn token(r: &Row) -> rusqlite::Result<TokenRow> {
    Ok(TokenRow {
        hash: r.get(0)?,
        grant_id: r.get(1)?,
        kind: r.get(2)?,
        expires_at: r.get(3)?,
        parent_hash: r.get(4)?,
        used_at: r.get(5)?,
    })
}

const TOKEN_COLS: &str = "hash, grant_id, kind, expires_at, parent_hash, used_at";

pub fn insert_token(c: &Connection, t: &TokenRow) -> DbResult<()> {
    c.execute(
        &format!("INSERT INTO agent_tokens ({TOKEN_COLS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6)"),
        params![
            t.hash,
            t.grant_id,
            t.kind,
            t.expires_at,
            t.parent_hash,
            t.used_at
        ],
    )?;
    Ok(())
}

pub fn get_token(c: &Connection, hash: &str) -> DbResult<Option<TokenRow>> {
    Ok(c.query_row(
        &format!("SELECT {TOKEN_COLS} FROM agent_tokens WHERE hash = ?1"),
        [hash],
        token,
    )
    .optional()?)
}

/// Refresh tokens made from `parent_hash` (its successors S1 / S2).
pub fn refresh_children(c: &Connection, parent_hash: &str) -> DbResult<Vec<TokenRow>> {
    let mut st = c.prepare(&format!(
        "SELECT {TOKEN_COLS} FROM agent_tokens WHERE parent_hash = ?1 AND kind = 'r' ORDER BY rowid"
    ))?;
    let rows = st
        .query_map([parent_hash], token)?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

/// Mark a token used; true when it was unused before (atomic).
pub fn mark_used(c: &Connection, hash: &str, now: i64) -> DbResult<bool> {
    Ok(c.execute(
        "UPDATE agent_tokens SET used_at = ?2 WHERE hash = ?1 AND used_at IS NULL",
        params![hash, now],
    )? > 0)
}

/// Kill a refresh token's pair: the refresh token stays as a used row (a later use is reuse),
/// its access tokens (children with kind 'a') are deleted.
pub fn kill_pair(c: &Connection, refresh_hash: &str, now: i64) -> DbResult<()> {
    c.execute(
        "UPDATE agent_tokens SET used_at = coalesce(used_at, ?2) WHERE hash = ?1",
        params![refresh_hash, now],
    )?;
    c.execute(
        "DELETE FROM agent_tokens WHERE parent_hash = ?1 AND kind = 'a'",
        [refresh_hash],
    )?;
    Ok(())
}

/// Drop expired requests, codes and tokens (used refresh rows are kept until they expire so a
/// late reuse is still detected).
pub fn sweep(c: &Connection, now: i64) -> DbResult<()> {
    c.execute("DELETE FROM oauth_requests WHERE expires_at <= ?1", [now])?;
    c.execute(
        "DELETE FROM oauth_codes WHERE expires_at <= ?1 - 3600",
        [now],
    )?;
    c.execute(
        "DELETE FROM agent_tokens WHERE expires_at <= ?1 - 86400",
        [now],
    )?;
    Ok(())
}
