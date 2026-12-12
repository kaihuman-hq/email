-- Mobile app devices (WP-S2): one row per paired phone. The Bearer token is never stored,
-- only its SHA-256 (like `sessions.id_hash`). Pairing codes live hashed in `auth_kv`
-- (`pair:<sha256>`).
CREATE TABLE devices (
    id_hash         TEXT PRIMARY KEY,          -- lowercase hex SHA-256 of the 256-bit token
    device_id       TEXT NOT NULL UNIQUE,      -- short public random id (revoke, logs)
    label           TEXT NOT NULL DEFAULT '',
    created         INTEGER NOT NULL,
    last_seen       INTEGER NOT NULL,          -- idle limit 90 days
    apns_token      TEXT,                      -- hex, NULL = no push
    apns_env        TEXT NOT NULL DEFAULT 'production'
                    CHECK (apns_env IN ('sandbox', 'production')),
    hide_content    INTEGER NOT NULL DEFAULT 0,
    last_push_error TEXT,
    last_push_at    INTEGER
);
