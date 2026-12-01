-- 011: Report spam reuses the delete machinery. `trash_dest` says where a trashed thread goes
-- after the undo window: NULL = Gmail's Trash, 'junk' = Gmail's Spam (`\Junk`).
ALTER TABLE threads ADD COLUMN trash_dest TEXT;
