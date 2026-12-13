-- Agent API, WP-C (plan docs/plans/agent-api-plan.md 2.2): agent drafts, idempotency, day counters.
-- `origin = 'agent'` rows are never mirrored to Gmail (`gmail_drafts::due` skips them) until the
-- owner edits one in the web app (`drafts::put` clears origin and send_requested_at).
ALTER TABLE drafts ADD COLUMN origin TEXT NOT NULL DEFAULT '';
ALTER TABLE drafts ADD COLUMN grant_id TEXT;
ALTER TABLE drafts ADD COLUMN send_requested_at INTEGER;
CREATE INDEX IF NOT EXISTS idx_drafts_agent ON drafts(grant_id) WHERE origin = 'agent';
CREATE TABLE IF NOT EXISTS agent_idem (
    grant_id  TEXT NOT NULL,
    key       TEXT NOT NULL,
    tool      TEXT NOT NULL,
    args_hash TEXT NOT NULL,
    result    TEXT NOT NULL,
    at        INTEGER NOT NULL,
    PRIMARY KEY (grant_id, key)
);
CREATE TABLE IF NOT EXISTS agent_day (
    grant_id TEXT NOT NULL,
    day      INTEGER NOT NULL,
    class    TEXT NOT NULL,
    n        INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (grant_id, day, class)
);
-- A's 041 owns this table; IF NOT EXISTS makes the order of 041 and 042 irrelevant.
CREATE TABLE IF NOT EXISTS agent_audit (
    id       INTEGER PRIMARY KEY AUTOINCREMENT,
    at       INTEGER NOT NULL,
    grant_id TEXT NOT NULL,
    ip       TEXT,
    event    TEXT NOT NULL,
    args     TEXT NOT NULL DEFAULT '',
    result   TEXT NOT NULL DEFAULT '',
    items    INTEGER NOT NULL DEFAULT 0,
    bytes    INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_agent_audit_at ON agent_audit(at);
CREATE INDEX IF NOT EXISTS idx_agent_audit_grant ON agent_audit(grant_id, at);
