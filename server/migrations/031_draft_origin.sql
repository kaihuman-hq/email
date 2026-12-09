-- Gmail draft import: who wrote the copy a `gmail_drafts` row points at.
-- origin 'ours' = a copy this server APPENDed (its Message-ID is ours); 'gmail' = a draft
-- imported from Gmail, `gm_msgid` = X-GM-MSGID of the imported copy (a re-save in Gmail keeps
-- the Message-ID but gets a new X-GM-MSGID).
ALTER TABLE gmail_drafts ADD COLUMN origin TEXT NOT NULL DEFAULT 'ours';
ALTER TABLE gmail_drafts ADD COLUMN gm_msgid INTEGER;
-- In-Reply-To / References lookup of imported drafts.
CREATE INDEX IF NOT EXISTS idx_messages_msgid_header ON messages(message_id_header);
