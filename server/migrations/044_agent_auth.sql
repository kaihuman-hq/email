-- Agent API WP-A: OAuth clients, pending authorize requests, codes, grants, tokens, audit.
-- Only SHA-256 hashes of secrets, codes, request ids and tokens are stored.
CREATE TABLE oauth_clients (
    id            TEXT PRIMARY KEY,
    name          TEXT NOT NULL,
    secret_hash   TEXT NOT NULL,
    redirects     TEXT NOT NULL,
    net           TEXT NOT NULL DEFAULT 'anthropic',
    created_at    INTEGER NOT NULL,
    connect_until INTEGER NOT NULL DEFAULT 0,
    disabled      INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE oauth_requests (
    id_hash      TEXT PRIMARY KEY,
    client_id    TEXT NOT NULL,
    redirect_uri TEXT NOT NULL,
    scopes       TEXT NOT NULL,
    challenge    TEXT NOT NULL,
    state        TEXT NOT NULL,
    resource     TEXT NOT NULL,
    expires_at   INTEGER NOT NULL,
    session_hash TEXT
);
CREATE TABLE oauth_codes (
    hash         TEXT PRIMARY KEY,
    grant_id     TEXT NOT NULL,
    client_id    TEXT NOT NULL,
    redirect_uri TEXT NOT NULL,
    challenge    TEXT NOT NULL,
    resource     TEXT NOT NULL,
    expires_at   INTEGER NOT NULL,
    used_at      INTEGER
);
CREATE TABLE agent_grants (
    id           TEXT PRIMARY KEY,
    client_id    TEXT,
    personal     INTEGER NOT NULL DEFAULT 0,
    name         TEXT NOT NULL,
    scopes       TEXT NOT NULL,
    net          TEXT NOT NULL,
    created_at   INTEGER NOT NULL,
    expires_at   INTEGER NOT NULL,
    last_used_at INTEGER,
    revoked_at   INTEGER,
    suspended_at INTEGER
);
CREATE TABLE agent_tokens (
    hash        TEXT PRIMARY KEY,
    grant_id    TEXT NOT NULL,
    kind        TEXT NOT NULL CHECK (kind IN ('a', 'r', 'p')),
    expires_at  INTEGER NOT NULL,
    parent_hash TEXT,
    used_at     INTEGER
);
CREATE INDEX idx_agent_tokens_grant ON agent_tokens(grant_id);
CREATE INDEX idx_agent_tokens_parent ON agent_tokens(parent_hash);
CREATE TABLE agent_audit (
    id       INTEGER PRIMARY KEY,
    at       INTEGER NOT NULL,
    grant_id TEXT,
    ip       TEXT,
    event    TEXT NOT NULL,
    args     TEXT NOT NULL DEFAULT '',
    result   TEXT NOT NULL DEFAULT '',
    items    INTEGER NOT NULL DEFAULT 0,
    bytes    INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX idx_agent_audit_at ON agent_audit(at);
CREATE INDEX idx_agent_audit_grant ON agent_audit(grant_id, at);
-- Addresses each grant was used from (personal tokens: a new one alerts the owner).
CREATE TABLE agent_grant_ips (
    grant_id TEXT NOT NULL,
    ip       TEXT NOT NULL,
    first_at INTEGER NOT NULL,
    last_at  INTEGER NOT NULL,
    PRIMARY KEY (grant_id, ip)
) WITHOUT ROWID;
