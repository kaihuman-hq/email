-- 004: workflow backend (docs/workflow-api.md): stacks, needs-action, user labels,
-- smart rules, spam snapshot. `workflow_backfill_v1` fills thread_labels and
-- needs_action for existing rows at startup (group keys are recomputed every start).
ALTER TABLE messages ADD COLUMN headers_json TEXT NOT NULL DEFAULT '{}';

ALTER TABLE threads ADD COLUMN group_key TEXT;
ALTER TABLE threads ADD COLUMN group_kind TEXT;
ALTER TABLE threads ADD COLUMN group_title TEXT;
ALTER TABLE threads ADD COLUMN needs_action INTEGER NOT NULL DEFAULT 0;
CREATE INDEX idx_threads_group ON threads(group_key, last_message_at DESC)
    WHERE group_key IS NOT NULL;
CREATE INDEX idx_threads_needs_action ON threads(last_message_at DESC)
    WHERE needs_action = 1;

-- User labels known in Gmail (LIST), decoded names.
CREATE TABLE gmail_labels (
    name TEXT PRIMARY KEY,
    updated_at INTEGER NOT NULL
);

-- User labels per thread (union over its messages' X-GM-LABELS).
CREATE TABLE thread_labels (
    gm_thrid INTEGER NOT NULL REFERENCES threads(gm_thrid) ON DELETE CASCADE,
    label TEXT NOT NULL,
    PRIMARY KEY (gm_thrid, label)
);
CREATE INDEX idx_thread_labels_label ON thread_labels(label);

CREATE TABLE smart_rules (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1,
    position INTEGER NOT NULL,
    conditions_json TEXT NOT NULL,
    actions_json TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

-- Last fetched snapshot of the \Junk mailbox (never mixed into containers).
CREATE TABLE spam_messages (
    gm_msgid INTEGER PRIMARY KEY,
    gm_thrid INTEGER NOT NULL,
    uid INTEGER NOT NULL,
    uid_validity INTEGER NOT NULL,
    from_addr TEXT NOT NULL,
    from_name TEXT NOT NULL DEFAULT '',
    subject TEXT NOT NULL,
    snippet TEXT NOT NULL,
    received_at INTEGER NOT NULL,
    fetched_at INTEGER NOT NULL
);

INSERT INTO pending_repairs (name) VALUES ('workflow_backfill_v1');
