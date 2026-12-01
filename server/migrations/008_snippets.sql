-- 007: text snippets expanded in the composer (`;name` + Space).
CREATE TABLE snippets (
    name TEXT PRIMARY KEY,
    body TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);
