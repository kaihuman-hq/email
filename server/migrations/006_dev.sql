-- 006: Dev view. threads.dev: 0 = not dev, 1 = detected (recomputed with the stacks),
-- 2 = moved to Dev by hand (survives recompute).
ALTER TABLE threads ADD COLUMN dev INTEGER NOT NULL DEFAULT 0;
CREATE INDEX idx_threads_dev ON threads(last_message_at DESC) WHERE dev > 0;
