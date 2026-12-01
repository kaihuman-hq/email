-- 009: per-row sender mail counts (case-insensitive lookup by sender address).
CREATE INDEX idx_messages_from_nocase ON messages(from_addr COLLATE NOCASE);
