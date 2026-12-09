-- fix2 search: long words of subjects and bodies, stored reversed, so a word's compounds
-- (`nummer` -> `kundennummer`) are one index range. Kept by `db::vocab_words::add` at ingest;
-- older messages up to `vocab_words_hi` are added by `vocab_words::backfill` after start.
CREATE TABLE IF NOT EXISTS vocab_words (
    rev TEXT PRIMARY KEY,
    n INTEGER NOT NULL DEFAULT 1
) WITHOUT ROWID;
INSERT OR REPLACE INTO app_kv (key, value)
    SELECT 'vocab_words_hi', CAST(coalesce(max(id), 0) AS TEXT) FROM messages;
