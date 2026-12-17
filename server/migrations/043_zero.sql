-- 043: inbox zero (plan `docs/plans/zero-plan.md`, section 4).
-- `triage_log`: one row per Done / Delete / Move / To do done by me (rule suggestions learn from it).
-- `suggestion_verdict`: Dismiss of a rule suggestion (30 days, the second for good).
-- `threads.notice_kind`: notice kind of the latest message (`workflow::notice::kind`).
CREATE TABLE triage_log (
  id INTEGER PRIMARY KEY, at INTEGER NOT NULL, gm_thrid INTEGER NOT NULL,
  from_addr TEXT NOT NULL, domain TEXT NOT NULL, group_key TEXT, list_id TEXT, kind TEXT,
  action TEXT NOT NULL,         -- done | delete | move:<container> | todo_done
  container TEXT NOT NULL, opened INTEGER NOT NULL, age_secs INTEGER NOT NULL,
  via TEXT NOT NULL             -- key | bulk | sweep | rule | expire | api
);
CREATE INDEX idx_triage_log_from ON triage_log(from_addr, at);
CREATE INDEX idx_triage_log_group ON triage_log(group_key, at);
CREATE INDEX idx_triage_log_list ON triage_log(list_id, at);
CREATE TABLE suggestion_verdict (key TEXT PRIMARY KEY, dismissals INTEGER NOT NULL, until INTEGER NOT NULL);
ALTER TABLE threads ADD COLUMN notice_kind TEXT;
CREATE INDEX idx_threads_notice ON threads(notice_kind) WHERE notice_kind IS NOT NULL;
-- `triage_log.human`: the sender was a person (not automated / bulk) when logged. Deleted mail is
-- purged soon after, so the guard cannot be read from `messages` later.
ALTER TABLE triage_log ADD COLUMN human INTEGER NOT NULL DEFAULT 0;
