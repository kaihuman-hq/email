-- v17 WP-2: files attached to outgoing mail. `outbox_id IS NULL` = uploaded, not yet queued
-- (purged after 2 days). `fwd = 1`: copied from the forwarded original (deleted, not released,
-- when a send is undone).
CREATE TABLE outbox_attachments (
    id           TEXT PRIMARY KEY,
    outbox_id    TEXT,
    pos          INTEGER NOT NULL DEFAULT 0,
    filename     TEXT NOT NULL,
    content_type TEXT NOT NULL,
    size         INTEGER NOT NULL,
    data         BLOB NOT NULL,
    fwd          INTEGER NOT NULL DEFAULT 0,
    created_at   INTEGER NOT NULL
);
CREATE INDEX idx_outbox_attachments_outbox ON outbox_attachments(outbox_id);
