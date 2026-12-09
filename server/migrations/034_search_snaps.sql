-- fix3 search: result snapshots (`db::search_snap`) move from process memory into the database,
-- so a restart no longer re-ranks a list that is being paged. 24 h TTL, 64 rows (code).
CREATE TABLE IF NOT EXISTS search_snaps (
    key TEXT PRIMARY KEY,
    q TEXT NOT NULL,
    now INTEGER NOT NULL,
    ranked TEXT NOT NULL,
    cut INTEGER NOT NULL,
    at INTEGER NOT NULL
);
-- Words of 7 letters are stored now (`vocab_words::MIN_LEN`): rebuild once through the backfill.
DELETE FROM vocab_words;
INSERT OR REPLACE INTO app_kv (key, value) VALUES ('vocab_words_at', '0');
INSERT OR REPLACE INTO app_kv (key, value)
    SELECT 'vocab_words_hi', CAST(coalesce(max(id), 0) AS TEXT) FROM messages;
