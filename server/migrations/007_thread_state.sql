-- 006: thread state (docs/workflow-api.md, "Thread state"): snooze, follow-up reminders,
-- mute, set aside. Times are unix seconds.
-- Snooze: the thread sits in `done` (with the Gmail label `Snoozed`) until `snoozed_until`;
-- `snooze_prev` is the container it returns to.
ALTER TABLE threads ADD COLUMN snoozed_until INTEGER;
ALTER TABLE threads ADD COLUMN snooze_prev TEXT;
CREATE INDEX idx_threads_snoozed ON threads(snoozed_until) WHERE snoozed_until IS NOT NULL;

-- Follow-up reminder: if nobody but me wrote in the thread after `remind_set_at`, the thread
-- returns to needs-answer (flagged) at `remind_at`. Local only.
ALTER TABLE threads ADD COLUMN remind_at INTEGER;
ALTER TABLE threads ADD COLUMN remind_set_at INTEGER;
CREATE INDEX idx_threads_remind ON threads(remind_at) WHERE remind_at IS NOT NULL;

-- Mute: new mail from others is archived and marked read (Gmail label `Muted`).
ALTER TABLE threads ADD COLUMN muted INTEGER NOT NULL DEFAULT 0;

-- Set aside: pinned threads list in /view/set-aside from every container; the newest message
-- carries Gmail's star (\Flagged).
ALTER TABLE threads ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0;
