-- 007: Delete (trash). `trashed_at` hides a thread from every list at once; after the undo
-- window it is moved to Gmail's Trash and deleted locally. `trash_committed` marks threads
-- handed to Gmail (claimed for the move, or already moved), so a late undo answers 409.
ALTER TABLE threads ADD COLUMN trashed_at INTEGER;
CREATE INDEX idx_threads_trashed ON threads(trashed_at) WHERE trashed_at IS NOT NULL;

CREATE TABLE trash_committed (
    gm_thrid INTEGER PRIMARY KEY,
    committed_at INTEGER NOT NULL
);
