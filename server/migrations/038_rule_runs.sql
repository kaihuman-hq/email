-- Log of smart-rule executions (one row per rule hit on one message / thread), kept 14 days.
-- Written by ingest (`source = 'ingest'`) and "apply to existing mail" (`source = 'apply'`).
-- `actions` = JSON array of the rule's actions as applied; rule name copied so the log survives
-- a rule rename / delete.
CREATE TABLE rule_runs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    at INTEGER NOT NULL,              -- unix seconds
    rule_id INTEGER NOT NULL,
    rule_name TEXT NOT NULL,
    source TEXT NOT NULL,             -- 'ingest' | 'apply'
    gm_thrid INTEGER NOT NULL,
    gm_msgid INTEGER,                 -- NULL for whole-thread applies
    from_addr TEXT NOT NULL DEFAULT '',
    subject TEXT NOT NULL DEFAULT '',
    actions TEXT NOT NULL DEFAULT '[]'
);
CREATE INDEX idx_rule_runs_at ON rule_runs(at);
CREATE INDEX idx_rule_runs_rule ON rule_runs(rule_id, at);
