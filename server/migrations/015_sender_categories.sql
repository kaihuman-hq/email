-- 015: manual sender categories. `pattern` is a lowercased address or `@domain`; auto
-- categories are computed on read and never stored.
CREATE TABLE sender_categories (
    pattern TEXT PRIMARY KEY COLLATE NOCASE,
    category TEXT NOT NULL,
    set_at INTEGER NOT NULL
);
