-- fix WP-4: Gmail's \Flagged per message, so "set aside" follows the star of the whole thread
-- even when one CHANGEDSINCE batch covers only some of its messages. `star_at` (unix ms) = when
-- our own star STORE was accepted; a flag fetch started before it is stale for that message.
ALTER TABLE messages ADD COLUMN flagged INTEGER NOT NULL DEFAULT 0;
ALTER TABLE messages ADD COLUMN star_at INTEGER NOT NULL DEFAULT 0;
-- Unknown before this migration: keep existing pins (every message of a pinned thread counts as
-- starred until Gmail reports it otherwise).
UPDATE messages SET flagged = 1 WHERE gm_thrid IN (SELECT gm_thrid FROM threads WHERE pinned = 1);

-- fix WP-4 item 5: write-ahead rows for MoveOut / APPEND (`db/imap_jobs.rs`). The request still
-- rides the channel for its ack; the row keeps it across a full channel, offline time and a
-- restart, and the worker runs leftover rows on (re)connect. One row per `key` (upsert).
CREATE TABLE imap_jobs (
    id INTEGER PRIMARY KEY,
    key TEXT NOT NULL UNIQUE,
    job TEXT NOT NULL,
    raw BLOB,
    created_at INTEGER NOT NULL
);
