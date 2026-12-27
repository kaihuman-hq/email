-- Offline outbox (native-feel): the browser sends each mail with a one-time `client_key`; a
-- replay after a lost answer finds the first send here instead of queuing the mail again.
-- `outbox_id` is NULL while the first request is still being handled.
CREATE TABLE send_keys (
    key        TEXT PRIMARY KEY,
    outbox_id  TEXT,
    later      INTEGER NOT NULL DEFAULT 0,
    send_at    INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL
);
CREATE INDEX idx_send_keys_created ON send_keys(created_at);
