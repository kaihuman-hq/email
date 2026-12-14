-- 042: Gmail size labels for archived threads (`Size/1MB+`, `Size/5MB+`, `Size/10MB+`).
-- `messages.size` = RFC822.SIZE (NULL = not known yet; filled at ingest, older rows by a
-- background UID FETCH pass). `threads.size_bytes` = sum over the thread, kept by triggers.
-- `threads.size_label` = the size label last mirrored to Gmail (NULL none, '?' = a message
-- was added since, so the whole thread is relabeled).
ALTER TABLE messages ADD COLUMN size INTEGER;
ALTER TABLE threads ADD COLUMN size_bytes INTEGER NOT NULL DEFAULT 0;
ALTER TABLE threads ADD COLUMN size_label TEXT;

CREATE TRIGGER messages_size_ai AFTER INSERT ON messages BEGIN
    UPDATE threads SET size_bytes = size_bytes + COALESCE(new.size, 0),
        size_label = CASE WHEN size_label IS NULL THEN NULL ELSE '?' END
    WHERE gm_thrid = new.gm_thrid;
END;

CREATE TRIGGER messages_size_ad AFTER DELETE ON messages BEGIN
    UPDATE threads SET size_bytes = MAX(size_bytes - COALESCE(old.size, 0), 0)
    WHERE gm_thrid = old.gm_thrid;
END;

CREATE TRIGGER messages_size_au AFTER UPDATE OF size, gm_thrid ON messages
WHEN old.size IS NOT new.size OR old.gm_thrid IS NOT new.gm_thrid BEGIN
    UPDATE threads SET size_bytes = MAX(size_bytes - COALESCE(old.size, 0), 0)
    WHERE gm_thrid = old.gm_thrid;
    UPDATE threads SET size_bytes = size_bytes + COALESCE(new.size, 0)
    WHERE gm_thrid = new.gm_thrid;
END;

-- Threads whose wanted size label differs from the mirrored one. The expression must stay
-- identical to `db::size_labels::WANTED` (a test checks that the query uses this index).
-- Trashed threads keep what they have.
CREATE INDEX idx_threads_size_due ON threads(gm_thrid)
WHERE size_label IS NOT (CASE
    WHEN trashed_at IS NOT NULL THEN size_label
    WHEN container <> 'done' THEN NULL
    WHEN size_bytes > 10485760 THEN 'Size/10MB+'
    WHEN size_bytes > 5242880 THEN 'Size/5MB+'
    WHEN size_bytes > 1048576 THEN 'Size/1MB+'
    ELSE NULL END);
