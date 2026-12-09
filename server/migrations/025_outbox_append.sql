-- v21 WP-E: Sent-Mail APPEND backoff for `sent_unarchived` rows (the provider already
-- delivered the mail; only the copy in Gmail's Sent is missing). After
-- `outbox::MAX_APPEND_TRIES` failures the row is shown as "Sent, but not filed in Gmail".
ALTER TABLE outbox ADD COLUMN append_tries INTEGER NOT NULL DEFAULT 0;
ALTER TABLE outbox ADD COLUMN append_next_at INTEGER NOT NULL DEFAULT 0;
