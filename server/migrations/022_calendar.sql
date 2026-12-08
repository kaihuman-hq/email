-- v18 calendar: Google Calendar account (sealed refresh token) and a read cache of expanded instances.
CREATE TABLE cal_account (id INTEGER PRIMARY KEY CHECK (id = 1), email TEXT NOT NULL, token BLOB NOT NULL,
  nonce BLOB NOT NULL, scope TEXT NOT NULL, tz TEXT NOT NULL DEFAULT '', connected_at INTEGER NOT NULL);
CREATE TABLE cal_events (id TEXT PRIMARY KEY, etag TEXT NOT NULL, recurring_id TEXT, ical_uid TEXT NOT NULL DEFAULT '',
  all_day INTEGER NOT NULL, start_ts INTEGER NOT NULL, end_ts INTEGER NOT NULL,
  start_date TEXT, end_date TEXT,
  tz TEXT NOT NULL DEFAULT '', status TEXT NOT NULL, summary TEXT NOT NULL, location TEXT NOT NULL DEFAULT '',
  description TEXT NOT NULL DEFAULT '', html_link TEXT NOT NULL DEFAULT '', meet_link TEXT NOT NULL DEFAULT '',
  organizer TEXT NOT NULL DEFAULT '', is_organizer INTEGER NOT NULL DEFAULT 1, my_status TEXT NOT NULL DEFAULT '',
  attendees TEXT NOT NULL DEFAULT '[]', rrule TEXT NOT NULL DEFAULT '', color TEXT NOT NULL DEFAULT '',
  fetched_at INTEGER NOT NULL);
CREATE INDEX cal_events_range ON cal_events (start_ts, end_ts);
CREATE TABLE cal_windows (from_ts INTEGER NOT NULL, to_ts INTEGER NOT NULL, fetched_at INTEGER NOT NULL,
  PRIMARY KEY (from_ts, to_ts));
