-- 003: one-time data repairs run by the sync worker at startup (row deleted when done).
-- inbox_triage_v1: labels were stored escaped (`\\Inbox`), so backfilled Inbox threads
-- landed in `done`; normalize stored labels and re-triage those threads locally.
CREATE TABLE pending_repairs (name TEXT PRIMARY KEY);
INSERT INTO pending_repairs (name) VALUES ('inbox_triage_v1');
