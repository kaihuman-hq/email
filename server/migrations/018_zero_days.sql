-- Inbox-zero game: one row per local day the app was open (counts only, no mail data).
CREATE TABLE zero_days (
    day       TEXT PRIMARY KEY,
    visits    INTEGER NOT NULL DEFAULT 0,
    peak      INTEGER NOT NULL DEFAULT 0,
    zero_at   INTEGER,
    zero_hits INTEGER NOT NULL DEFAULT 0
);
