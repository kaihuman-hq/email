-- v22 WP-C: drafts on the server. `key` = the browser's localStorage key without `draft:`
-- (`new`, `<thrid>`, `resend:<id>`); `fields` = JSON (to, cc, bcc, subject, mode, ...);
-- `updated_at` = the browser's clock (ms) at the edit, used for "older write loses" (409).
CREATE TABLE IF NOT EXISTS drafts (
    key TEXT PRIMARY KEY,
    body TEXT NOT NULL,
    fields TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_drafts_updated ON drafts(updated_at);
