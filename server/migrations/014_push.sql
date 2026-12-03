-- 013: Web Push subscriptions, pending notification notes, small key/value settings.
CREATE TABLE push_subscriptions (
    endpoint TEXT PRIMARY KEY,
    p256dh TEXT NOT NULL,
    auth TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    last_ok_at INTEGER,
    last_error TEXT
);
CREATE TABLE push_notes (
    id INTEGER PRIMARY KEY,
    created_at INTEGER NOT NULL,
    gm_thrid INTEGER,
    title TEXT NOT NULL,
    body TEXT NOT NULL
);
CREATE TABLE app_kv (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
