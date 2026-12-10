-- "Send separately": the copies of a file share the original's bytes (`blob_of` = id of the row
-- that holds `data`; the copy keeps an empty `data`). Deleting a holder first hands the bytes to
-- one dependent (`outbox_attachments::promote_holders`).
ALTER TABLE outbox_attachments ADD COLUMN blob_of TEXT;
CREATE INDEX idx_outbox_attachments_blob_of ON outbox_attachments(blob_of);
