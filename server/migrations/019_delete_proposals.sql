-- 019: Delete proposals (v16 WP-B). `delete_log`: one row per thread moved to Gmail's
-- Trash (written by `trash::commit`; no subject, no body). `proposal_verdict`: "Keep"
-- answers, per thread (`thread:<id>`) and per key (`from:a@b`, `stack:..`, `list:..`,
-- `domain:..`). `proposal_trash`: threads deleted from a proposal, until their commit.
CREATE TABLE delete_log (
    id INTEGER PRIMARY KEY,
    at INTEGER NOT NULL,
    gm_thrid INTEGER NOT NULL,
    from_addr TEXT NOT NULL,
    domain TEXT NOT NULL,
    group_key TEXT,
    list_id TEXT,
    category TEXT,
    container TEXT NOT NULL,
    opened INTEGER NOT NULL,
    age_secs INTEGER NOT NULL,
    via_proposal INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX idx_delete_log_from ON delete_log(from_addr);
CREATE INDEX idx_delete_log_domain ON delete_log(domain);
CREATE INDEX idx_delete_log_group ON delete_log(group_key) WHERE group_key IS NOT NULL;
CREATE INDEX idx_delete_log_list ON delete_log(list_id) WHERE list_id IS NOT NULL;

CREATE TABLE proposal_verdict (
    key TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    keeps INTEGER NOT NULL,
    at INTEGER NOT NULL
);

CREATE TABLE proposal_trash (
    gm_thrid INTEGER PRIMARY KEY,
    at INTEGER NOT NULL
);
