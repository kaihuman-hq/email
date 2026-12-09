-- v20 WP-A (scale): indexes for lists / counts / search, and two aggregate tables kept by
-- triggers: `sender_stats` (per sender address) and `contacts` (per correspondent address).
-- Both are filled for existing mail by `db::stats::rebuild` at start (`app_kv` `stats_v`);
-- the triggers keep them current afterwards. Counts include trashed (not yet purged) mail;
-- readers subtract trashed threads where the old scans excluded them.

CREATE INDEX idx_threads_live ON threads(container, unread_count) WHERE trashed_at IS NULL;
CREATE INDEX idx_threads_unread_date ON threads(container, last_message_at DESC)
  WHERE trashed_at IS NULL AND unread_count > 0;
CREATE INDEX idx_threads_date_live ON threads(last_message_at DESC) WHERE trashed_at IS NULL;
CREATE INDEX idx_threads_pinned ON threads(last_message_at DESC) WHERE pinned = 1;
CREATE INDEX idx_messages_from_cover ON messages(from_addr COLLATE NOCASE, gm_thrid);
-- FTS hit -> thread without touching the wide message rows (search phases 1 and 2).
CREATE INDEX idx_messages_fts_cover ON messages(id, gm_thrid, received_at, gm_msgid);
CREATE INDEX idx_messages_att ON messages(gm_thrid) WHERE has_attachments = 1;
CREATE INDEX idx_thread_labels_cover ON thread_labels(label, gm_thrid);

-- n = stored messages from the address; bulk = any of them has List-Unsubscribe;
-- name = MAX(from_name); last_at = newest received_at. name / bulk / last_at only grow.
CREATE TABLE sender_stats (
    addr TEXT PRIMARY KEY COLLATE NOCASE,
    n INTEGER NOT NULL,
    bulk INTEGER NOT NULL DEFAULT 0,
    name TEXT NOT NULL DEFAULT '',
    last_at INTEGER NOT NULL DEFAULT 0
);

-- sent = To / Cc appearances in my mail (`app_kv` `stats_me`), recv = other appearances
-- (sender, or To / Cc of mail not from me). name = raw display name from my newest mail to
-- the address (cleaned on read), name_at = that mail's time. Score on read: sent * 5 + recv.
CREATE TABLE contacts (
    email TEXT PRIMARY KEY COLLATE NOCASE,
    name TEXT NOT NULL DEFAULT '',
    name_at INTEGER NOT NULL DEFAULT 0,
    sent INTEGER NOT NULL DEFAULT 0,
    recv INTEGER NOT NULL DEFAULT 0,
    last_at INTEGER NOT NULL DEFAULT 0
);

-- To / Cc entries of every message, parsed like `contacts::parse_addr` ("Name <a@b>" or
-- "a@b"); `ok` = a plausible address (has '@', no whitespace); `mine` = sent by me.
CREATE VIEW stats_rcpt AS
SELECT id, received_at, mine,
       lower(CASE WHEN l > 0 AND r > l THEN trim(substr(a, l + 1, r - l - 1), ' ' || char(9, 10, 13))
                  ELSE a END) AS email,
       CASE WHEN l > 0 AND r > l
            THEN trim(trim(trim(substr(a, 1, l - 1), ' ' || char(9, 10, 13)), '"'), ' ' || char(9, 10, 13))
            ELSE '' END AS name
FROM (
    SELECT id, received_at, a, instr(a, '<') AS l, instr(a, '>') AS r,
           lower(f) IN (SELECT value FROM json_each(
               COALESCE((SELECT value FROM app_kv WHERE key = 'stats_me'), '[]'))) AS mine
    FROM (
        SELECT m.id, m.received_at, m.from_addr AS f,
               trim(j.value, ' ' || char(9, 10, 13)) AS a, j.type AS ty
        FROM messages m,
             json_each(CASE WHEN json_valid(m.to_addrs) THEN m.to_addrs ELSE '[]' END) j
        UNION ALL
        SELECT m.id, m.received_at, m.from_addr,
               trim(j.value, ' ' || char(9, 10, 13)), j.type
        FROM messages m,
             json_each(CASE WHEN json_valid(m.cc_addrs) THEN m.cc_addrs ELSE '[]' END) j
    )
    WHERE ty = 'text'
)
WHERE instr(email, '@') > 0 AND instr(email, ' ') = 0 AND instr(email, char(9)) = 0
  AND instr(email, char(10)) = 0 AND instr(email, char(13)) = 0;

CREATE TRIGGER messages_stats_ai AFTER INSERT ON messages BEGIN
    INSERT INTO sender_stats (addr, n, bulk, name, last_at)
    SELECT lower(new.from_addr), 1, new.headers_json LIKE '%"list-unsubscribe"%', new.from_name,
           new.received_at
    WHERE new.from_addr != ''
    ON CONFLICT(addr) DO UPDATE SET n = n + 1, bulk = max(bulk, excluded.bulk),
        name = max(name, excluded.name), last_at = max(last_at, excluded.last_at);
    INSERT INTO contacts (email, recv, last_at)
    SELECT lower(new.from_addr), 1, new.received_at WHERE new.from_addr != ''
    ON CONFLICT(email) DO UPDATE SET recv = recv + 1, last_at = max(last_at, excluded.last_at);
    INSERT INTO contacts (email, name, name_at, sent, recv, last_at)
    SELECT email, CASE WHEN mine THEN name ELSE '' END,
           CASE WHEN mine AND name != '' THEN received_at ELSE 0 END,
           mine, NOT mine, received_at
    FROM stats_rcpt WHERE id = new.id
    ON CONFLICT(email) DO UPDATE SET sent = sent + excluded.sent, recv = recv + excluded.recv,
        name = CASE WHEN excluded.name != '' AND excluded.name_at >= name_at
                    THEN excluded.name ELSE name END,
        name_at = CASE WHEN excluded.name != '' AND excluded.name_at >= name_at
                       THEN excluded.name_at ELSE name_at END,
        last_at = max(last_at, excluded.last_at);
END;

-- BEFORE, so `stats_rcpt` still sees the row (also on ON DELETE CASCADE from threads).
CREATE TRIGGER messages_stats_bd BEFORE DELETE ON messages BEGIN
    UPDATE sender_stats SET n = n - 1 WHERE addr = lower(old.from_addr);
    DELETE FROM sender_stats WHERE addr = lower(old.from_addr) AND n <= 0;
    UPDATE contacts SET recv = recv - 1 WHERE email = lower(old.from_addr) AND old.from_addr != '';
    UPDATE contacts SET
        sent = sent - (SELECT COUNT(*) FROM stats_rcpt r
                       WHERE r.id = old.id AND r.email = contacts.email AND r.mine),
        recv = recv - (SELECT COUNT(*) FROM stats_rcpt r
                       WHERE r.id = old.id AND r.email = contacts.email AND NOT r.mine)
    WHERE email IN (SELECT email FROM stats_rcpt WHERE id = old.id);
    DELETE FROM contacts WHERE sent + recv <= 0
      AND (email = lower(old.from_addr) OR email IN (SELECT email FROM stats_rcpt WHERE id = old.id));
END;

-- A re-ingest may rewrite the sender, its name or the headers (upsert DO UPDATE).
CREATE TRIGGER messages_stats_au AFTER UPDATE OF from_addr, from_name, headers_json ON messages BEGIN
    UPDATE sender_stats SET n = n - 1
    WHERE addr = lower(old.from_addr) AND lower(old.from_addr) != lower(new.from_addr);
    DELETE FROM sender_stats WHERE addr = lower(old.from_addr) AND n <= 0;
    INSERT INTO sender_stats (addr, n, bulk, name, last_at)
    SELECT lower(new.from_addr), lower(old.from_addr) != lower(new.from_addr),
           new.headers_json LIKE '%"list-unsubscribe"%', new.from_name, new.received_at
    WHERE new.from_addr != ''
    ON CONFLICT(addr) DO UPDATE SET n = n + excluded.n, bulk = max(bulk, excluded.bulk),
        name = max(name, excluded.name), last_at = max(last_at, excluded.last_at);
    UPDATE contacts SET recv = recv - 1
    WHERE email = lower(old.from_addr) AND lower(old.from_addr) != lower(new.from_addr);
    DELETE FROM contacts WHERE email = lower(old.from_addr) AND sent + recv <= 0;
    INSERT INTO contacts (email, recv, last_at)
    SELECT lower(new.from_addr), 1, new.received_at
    WHERE new.from_addr != '' AND lower(old.from_addr) != lower(new.from_addr)
    ON CONFLICT(email) DO UPDATE SET recv = recv + 1, last_at = max(last_at, excluded.last_at);
END;
