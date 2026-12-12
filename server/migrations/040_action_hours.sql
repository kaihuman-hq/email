-- Home view (WP-B): what I did with mail, per UTC hour and kind: 'archived' (moved to Done),
-- 'deleted' (trashed), 'spam' (reported). Kept by triggers on `threads`, so every path (keys,
-- bulk, stacks, rules) counts. An undo soon after (trash cleared within 15 min, Done left)
-- takes one back from the current hour when it is there. Rows older than 28 days are pruned
-- on insert. Hours, not days: the browser's local day is cut from them (the server has no
-- time zone).
CREATE TABLE action_hours (
    hour INTEGER NOT NULL,
    kind TEXT NOT NULL,
    n INTEGER NOT NULL,
    PRIMARY KEY (hour, kind)
) WITHOUT ROWID;

CREATE TRIGGER threads_action_done AFTER UPDATE OF container ON threads
WHEN new.container = 'done' AND old.container != 'done'
BEGIN
    INSERT INTO action_hours (hour, kind, n)
    VALUES (CAST(strftime('%s', 'now') AS INTEGER) / 3600, 'archived', 1)
    ON CONFLICT(hour, kind) DO UPDATE SET n = n + 1;
    DELETE FROM action_hours
    WHERE hour < CAST(strftime('%s', 'now') AS INTEGER) / 3600 - 28 * 24;
END;

CREATE TRIGGER threads_action_undone AFTER UPDATE OF container ON threads
WHEN old.container = 'done' AND new.container != 'done'
BEGIN
    UPDATE action_hours SET n = n - 1
    WHERE hour = CAST(strftime('%s', 'now') AS INTEGER) / 3600 AND kind = 'archived' AND n > 0;
END;

CREATE TRIGGER threads_action_trash AFTER UPDATE OF trashed_at ON threads
WHEN old.trashed_at IS NULL AND new.trashed_at IS NOT NULL
BEGIN
    INSERT INTO action_hours (hour, kind, n)
    VALUES (CAST(strftime('%s', 'now') AS INTEGER) / 3600,
            CASE WHEN new.trash_dest = 'junk' THEN 'spam' ELSE 'deleted' END, 1)
    ON CONFLICT(hour, kind) DO UPDATE SET n = n + 1;
    DELETE FROM action_hours
    WHERE hour < CAST(strftime('%s', 'now') AS INTEGER) / 3600 - 28 * 24;
END;

CREATE TRIGGER threads_action_untrash AFTER UPDATE OF trashed_at ON threads
WHEN old.trashed_at IS NOT NULL AND new.trashed_at IS NULL
 AND old.trashed_at >= CAST(strftime('%s', 'now') AS INTEGER) - 900
BEGIN
    UPDATE action_hours SET n = n - 1
    WHERE hour = CAST(strftime('%s', 'now') AS INTEGER) / 3600
      AND kind = CASE WHEN old.trash_dest = 'junk' THEN 'spam' ELSE 'deleted' END AND n > 0;
END;
