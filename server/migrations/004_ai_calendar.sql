-- 004: Phase 3. Cached AI results per thread and stored inline .ics invites.

-- One row per (thread, kind); `msg_key` is the thread's latest gm_msgid when the
-- value was computed, so a new message makes the cached value stale.
CREATE TABLE ai_cache (
    gm_thrid INTEGER NOT NULL REFERENCES threads(gm_thrid) ON DELETE CASCADE,
    kind TEXT NOT NULL,          -- 'triage' | 'extract' | 'draft'
    msg_key INTEGER NOT NULL,
    value_json TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (gm_thrid, kind)
);

-- First text/calendar part of a message (spec §7.6 v1) + the RSVP we sent.
CREATE TABLE message_ics (
    gm_msgid INTEGER PRIMARY KEY REFERENCES messages(gm_msgid) ON DELETE CASCADE,
    ics TEXT NOT NULL,
    rsvp TEXT,                   -- 'accepted' | 'tentative' | 'declined'
    rsvp_at INTEGER,
    rsvp_outbox_id TEXT          -- outbox row; an undone (deleted) row voids `rsvp`
);
