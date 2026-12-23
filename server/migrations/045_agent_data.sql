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
-- agent_audit lives in 041 (WP-A).
