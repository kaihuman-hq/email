-- 006: thread state (docs/workflow-api.md, "Thread state"): snooze, follow-up reminders,
-- mute, set aside. Times are unix seconds.
-- Snooze: the thread sits in `done` (with the Gmail label `Snoozed`) until `snoozed_until`;
-- `snooze_prev` is the container it returns to.
ALTER TABLE threads ADD COLUMN snoozed_until INTEGER;
ALTER TABLE threads ADD COLUMN snooze_prev TEXT;
CREATE INDEX idx_threads_snoozed ON threads(snoozed_until) WHERE snoozed_until IS NOT NULL;
