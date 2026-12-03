-- Attachment file names per message, for `filename:` search (v11-b). Filled at ingest;
-- mail synced before this migration has none until it is fetched again.
CREATE TABLE message_attachments (
    gm_msgid INTEGER NOT NULL,
    filename TEXT NOT NULL,
    PRIMARY KEY (gm_msgid, filename)
);
