-- Auth: server-side sessions, passkeys, small key/value store (WS-A, A1).
CREATE TABLE sessions (
    id_hash      TEXT PRIMARY KEY,           -- lowercase hex SHA-256 of the raw session id
    created      INTEGER NOT NULL,
    last_seen    INTEGER NOT NULL,
    expires      INTEGER NOT NULL,           -- absolute expiry (unix s)
    label        TEXT NOT NULL DEFAULT '',
    stepup_until INTEGER NOT NULL DEFAULT 0,
    scope        TEXT NOT NULL DEFAULT 'full' -- 'full' | 'enrol'
);
CREATE INDEX idx_sessions_expires ON sessions(expires);

CREATE TABLE passkeys (
    cred_id    TEXT PRIMARY KEY,             -- base64url
    public_key BLOB NOT NULL,                -- COSE key bytes
    alg        INTEGER NOT NULL,
    sign_count INTEGER NOT NULL DEFAULT 0,
    name       TEXT NOT NULL DEFAULT '',
    created    INTEGER NOT NULL,
    last_used  INTEGER
);

CREATE TABLE auth_kv (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
