-- 012: signature (markdown) per sending identity address.
CREATE TABLE signatures (
    address TEXT PRIMARY KEY,
    body TEXT NOT NULL,
    on_new INTEGER NOT NULL DEFAULT 1,
    on_reply INTEGER NOT NULL DEFAULT 1,
    updated_at INTEGER NOT NULL
);
