-- 001_init: schema per docs/spec.md §5 (+ outbox statuses from docs/phase1-plan.md).
-- Connection PRAGMAs (WAL, foreign_keys, synchronous) are applied by db::Db::open.

-- 1. IMAP sync cursor for [Gmail]/All Mail
CREATE TABLE sync_state (
    mailbox TEXT PRIMARY KEY,
    uid_validity INTEGER NOT NULL,
    last_uid INTEGER NOT NULL DEFAULT 0,
    highest_modseq INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL
);

-- 2. Threads (keyed by Gmail's canonical 64-bit X-GM-THRID)
CREATE TABLE threads (
    gm_thrid INTEGER PRIMARY KEY,
    subject TEXT NOT NULL,
    snippet TEXT NOT NULL,
    last_message_at INTEGER NOT NULL,
    unread_count INTEGER NOT NULL DEFAULT 0,
    -- Maps 1:1 to Gmail labels: 'screener', 'needs-answer', 'waiting', 'feed', 'paper-trail', 'done'
    container TEXT NOT NULL DEFAULT 'screener',
    kaihuman_ref TEXT -- External ID / deep link once promoted to kaihuman
);

CREATE INDEX idx_threads_container_date ON threads(container, last_message_at DESC);

-- 3. Individual messages (keyed by X-GM-MSGID)
CREATE TABLE messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT, -- Rowid for FTS5 external content sync
    gm_msgid INTEGER NOT NULL UNIQUE,
    gm_thrid INTEGER NOT NULL REFERENCES threads(gm_thrid) ON DELETE CASCADE,
    imap_uid INTEGER NOT NULL,
    message_id_header TEXT NOT NULL,      -- RFC 5322 Message-ID (for In-Reply-To)
    in_reply_to TEXT,
    references_header TEXT,
    from_addr TEXT NOT NULL,
    from_name TEXT NOT NULL DEFAULT '',
    to_addrs TEXT NOT NULL,               -- JSON array of strings
    cc_addrs TEXT NOT NULL DEFAULT '[]',  -- JSON array of strings
    subject TEXT NOT NULL,
    body_text TEXT NOT NULL,
    body_html_clean TEXT,                 -- Pre-sanitized with ammonia (spy pixels stripped)
    labels_json TEXT NOT NULL DEFAULT '[]',
    is_read INTEGER NOT NULL DEFAULT 0,
    has_attachments INTEGER NOT NULL DEFAULT 0,
    has_ics INTEGER NOT NULL DEFAULT 0,
    received_at INTEGER NOT NULL
);

CREATE INDEX idx_messages_thread ON messages(gm_thrid, received_at ASC);

-- 4. Full-Text Search (external content table -> zero duplicate text storage)
CREATE VIRTUAL TABLE messages_fts USING fts5(
    from_name,
    from_addr,
    subject,
    body_text,
    content='messages',
    content_rowid='id',
    tokenize='porter unicode61'
);

CREATE TRIGGER messages_ai AFTER INSERT ON messages BEGIN
    INSERT INTO messages_fts(rowid, from_name, from_addr, subject, body_text)
    VALUES (new.id, new.from_name, new.from_addr, new.subject, new.body_text);
END;

CREATE TRIGGER messages_ad AFTER DELETE ON messages BEGIN
    INSERT INTO messages_fts(messages_fts, rowid, from_name, from_addr, subject, body_text)
    VALUES ('delete', old.id, old.from_name, old.from_addr, old.subject, old.body_text);
END;

-- Added vs spec: keep FTS in sync when an upsert rewrites indexed columns.
CREATE TRIGGER messages_au AFTER UPDATE OF from_name, from_addr, subject, body_text ON messages BEGIN
    INSERT INTO messages_fts(messages_fts, rowid, from_name, from_addr, subject, body_text)
    VALUES ('delete', old.id, old.from_name, old.from_addr, old.subject, old.body_text);
    INSERT INTO messages_fts(rowid, from_name, from_addr, subject, body_text)
    VALUES (new.id, new.from_name, new.from_addr, new.subject, new.body_text);
END;

-- 5. HEY-style Screener & Deterministic Routing Rules
CREATE TABLE sender_rules (
    pattern TEXT PRIMARY KEY, -- Exact email ('boss@co.com') or domain ('@substack.com'), lowercase
    action TEXT NOT NULL,     -- 'allow' | 'block'
    target_container TEXT NOT NULL, -- 'needs-answer' | 'feed' | 'paper-trail' | 'done'
    created_at INTEGER NOT NULL
);

-- 6. Local Outbox (Undo Send + retry queue)
CREATE TABLE outbox (
    id TEXT PRIMARY KEY,      -- UUID v4
    from_identity TEXT NOT NULL,
    payload_json TEXT NOT NULL, -- Serialized OutgoingEmail
    send_at INTEGER NOT NULL, -- Unix timestamp (now + 10s for Undo Send)
    -- 'queued' | 'sending' | 'sent' | 'sent_unarchived' | 'failed'
    status TEXT NOT NULL DEFAULT 'queued',
    attempts INTEGER NOT NULL DEFAULT 0,
    last_error TEXT
);

CREATE INDEX idx_outbox_status_send_at ON outbox(status, send_at);
