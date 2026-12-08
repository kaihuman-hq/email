-- v20 WP-B: durable queue of Gmail mutations (label / flag STOREs). Rows are deleted once Gmail
-- answered OK; NO / BAD backs off (`next_at`) and parks after 5 tries (`last_error` kept).
CREATE TABLE imap_queue (id INTEGER PRIMARY KEY, gm_thrid INTEGER, cmd TEXT NOT NULL,
  tries INTEGER NOT NULL DEFAULT 0, next_at INTEGER NOT NULL DEFAULT 0, last_error TEXT,
  created_at INTEGER NOT NULL);
CREATE INDEX imap_queue_due ON imap_queue (tries, next_at);
CREATE INDEX imap_queue_thread ON imap_queue (gm_thrid);
