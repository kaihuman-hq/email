-- 002: Screener hint (spec §7.3 step 3): unknown sender with a List-Unsubscribe header.
ALTER TABLE threads ADD COLUMN suggest_feed INTEGER NOT NULL DEFAULT 0;
