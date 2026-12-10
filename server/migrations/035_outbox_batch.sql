-- "Send separately": the N rows of one separate send share a batch id (the undo toast's id),
-- so an undo cancels all of them; NULL for ordinary sends.
ALTER TABLE outbox ADD COLUMN batch_id TEXT;
CREATE INDEX idx_outbox_batch ON outbox(batch_id) WHERE batch_id IS NOT NULL;
