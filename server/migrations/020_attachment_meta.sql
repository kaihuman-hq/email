-- Attachment metadata per message (v17): download index, type and size.
-- Rebuilt without the (gm_msgid, filename) key so two attachments of one message may share a
-- name. Rows from before this migration keep NULL idx / content_type / size.
CREATE TABLE message_attachments_new (
    gm_msgid INTEGER NOT NULL,
    filename TEXT NOT NULL,
    idx INTEGER,
    content_type TEXT,
    size INTEGER
);
INSERT INTO message_attachments_new (gm_msgid, filename)
    SELECT gm_msgid, filename FROM message_attachments ORDER BY rowid;
DROP TABLE message_attachments;
ALTER TABLE message_attachments_new RENAME TO message_attachments;
CREATE INDEX idx_message_attachments_msg ON message_attachments(gm_msgid);
