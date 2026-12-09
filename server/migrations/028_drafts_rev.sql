-- fix WP-2: drafts across devices, with files, mirrored to Gmail.
-- `rev` = server revision, +1 per accepted write (optimistic concurrency: a PUT names the rev
-- it was based on; another rev answers 409). `saved_at` = server clock (s) of the last write.
ALTER TABLE drafts ADD COLUMN rev INTEGER NOT NULL DEFAULT 0;
ALTER TABLE drafts ADD COLUMN saved_at INTEGER NOT NULL DEFAULT 0;
-- Pending uploads held by a draft (`draft_key` = drafts.key): kept past the 2-day purge while
-- the draft exists, deleted with it (discard, cap). Attaching to an outbox row keeps the key
-- (an undone send gives the files back to the draft).
ALTER TABLE outbox_attachments ADD COLUMN draft_key TEXT;
CREATE INDEX IF NOT EXISTS idx_outbox_attachments_draft ON outbox_attachments(draft_key);
-- Gmail copy of a draft ([Gmail]/Drafts, APPEND with \Draft). One row per draft key:
-- `message_id` of the copy in Gmail (NULL = none yet), `synced_rev` = drafts.rev it holds.
CREATE TABLE IF NOT EXISTS gmail_drafts (
    key        TEXT PRIMARY KEY,
    message_id TEXT,
    synced_rev INTEGER NOT NULL DEFAULT 0,
    tries      INTEGER NOT NULL DEFAULT 0,
    next_at    INTEGER NOT NULL DEFAULT 0,
    error      TEXT
);
-- Old Gmail copies to remove (replaced, sent, discarded), by Message-ID.
CREATE TABLE IF NOT EXISTS gmail_drafts_trash (
    message_id TEXT PRIMARY KEY,
    tries      INTEGER NOT NULL DEFAULT 0,
    next_at    INTEGER NOT NULL DEFAULT 0
);
