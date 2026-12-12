-- Home view (WP-B): mail arrivals per UTC hour (`hour` = received_at / 3600) for the arrival
-- chart (24 h / 7 d / 4 w). Counts mail not sent by me (`app_kv` `stats_me`). Arrivals stay
-- counted when the mail is later deleted. Rows older than 28 days are pruned by the insert
-- trigger itself (primary-key range, cheap). Seeded once from `messages` (last 28 days).
CREATE TABLE arrival_hours (
    hour INTEGER PRIMARY KEY,
    n INTEGER NOT NULL
);

-- Heat map / report ranges by date without touching the wide message rows.
CREATE INDEX idx_messages_received ON messages(received_at, from_addr);

CREATE TRIGGER messages_arrival_ai AFTER INSERT ON messages
WHEN new.received_at >= CAST(strftime('%s', 'now') AS INTEGER) - 28 * 86400
 AND lower(new.from_addr) NOT IN (SELECT value FROM json_each(
       COALESCE((SELECT value FROM app_kv WHERE key = 'stats_me'), '[]')))
BEGIN
    INSERT INTO arrival_hours (hour, n) VALUES (new.received_at / 3600, 1)
    ON CONFLICT(hour) DO UPDATE SET n = n + 1;
    DELETE FROM arrival_hours
    WHERE hour < CAST(strftime('%s', 'now') AS INTEGER) / 3600 - 28 * 24;
END;

INSERT INTO arrival_hours (hour, n)
SELECT received_at / 3600, COUNT(*) FROM messages
WHERE received_at >= CAST(strftime('%s', 'now') AS INTEGER) - 28 * 86400
  AND lower(from_addr) NOT IN (SELECT value FROM json_each(
        COALESCE((SELECT value FROM app_kv WHERE key = 'stats_me'), '[]')))
GROUP BY 1;
