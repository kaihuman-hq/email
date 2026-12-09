-- fix2 drafts: when the Gmail copy a `gmail_drafts` row names was written (APPEND or import),
-- unix seconds. A copy younger than `gmail_drafts::CHECK_MIN_AGE` is not checked for having
-- vanished (Gmail search may not find it yet). Older rows: 0 (checked).
ALTER TABLE gmail_drafts ADD COLUMN appended_at INTEGER NOT NULL DEFAULT 0;
