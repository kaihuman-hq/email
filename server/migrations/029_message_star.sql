-- fix WP-4: Gmail's \Flagged per message, so "set aside" follows the star of the whole thread
-- even when one CHANGEDSINCE batch covers only some of its messages. `star_at` (unix ms) = when
-- our own star STORE was accepted; a flag fetch started before it is stale for that message.
ALTER TABLE messages ADD COLUMN flagged INTEGER NOT NULL DEFAULT 0;
ALTER TABLE messages ADD COLUMN star_at INTEGER NOT NULL DEFAULT 0;
-- Unknown before this migration: keep existing pins (every message of a pinned thread counts as
-- starred until Gmail reports it otherwise).
UPDATE messages SET flagged = 1 WHERE gm_thrid IN (SELECT gm_thrid FROM threads WHERE pinned = 1);
