# Google Calendar on mail credentials (UX v15): findings

Question: can the agenda use the same infra/credentials as mail (Gmail IMAP + app password)?

## Options

| Option | Credentials | Verdict |
|---|---|---|
| IMAP | app password | No: IMAP has no calendar. |
| CalDAV (`apidata.googleusercontent.com/caldav/v2`) | OAuth 2.0 only (client id/secret + token); Basic auth is refused, so the app password does not work | Same cost as the existing API path, plus a DAV client. Rejected. |
| Google Calendar API (existing, `calendar/mod.rs`) | OAuth client + refresh token (3 secrets) | Works, heavy setup. Kept. |
| Secret address in iCal format (`.../private-<token>/basic.ics`) | one URL = one secret | **Chosen**: read-only, HTTPS, no OAuth, no Google Cloud project. |
| Gmail invite `.ics` (already in `message_ics`) | none | Only invites that reached the inbox; no own or recurring events. Not an agenda source. |

Sources: Google CalDAV guide (OAuth required, `developers.google.com/workspace/calendar/caldav`),
Calendar help "Sync your calendar with computer programs" (secret address; "Reset" invalidates it).

## Choice

`[calendar] ical_url_env` (default `GOOGLE_CALENDAR_ICAL_URL`) names an env var holding the secret URL.
When it is set it wins over the OAuth secrets; `enabled = true` is still required. The URL is a bearer
secret: only the env NAME is in config, errors use `reqwest::Error::without_url`, https is required
(plain http only for loopback, tests / mock). Nothing is stored: `GET /agenda` fetches on demand and
reuses the existing 5 min in-memory cache. Feed limit 10 MB, 500 events.

Code: `calendar/feed.rs` (parse with the `ics.rs` line helpers, expand recurrences, sort) and
`calendar::agenda` (source choice). Same `AgendaEvent` and strip as the API path, so nothing changed in the UI.
Mock mode: the demo serves a feed on `127.0.0.1:8098`; run
`GOOGLE_CALENDAR_ICAL_URL=http://127.0.0.1:8098/cal.ics DEMO_MOCK=1 cargo run -p email-server --example demo`.

## Gaps

- No time zone database: `Z` times get a fixed `ical_offset_minutes` (no DST; set 60 / 120 by season);
  `TZID` and floating times show as written (right when the TZID is yours). Same UTC-day gap as before.
- Recurrence: DAILY / WEEKLY (+BYDAY) / MONTHLY (same day number) / YEARLY with INTERVAL, COUNT, UNTIL, EXDATE,
  RECURRENCE-ID overrides. Not: BYMONTHDAY / BYSETPOS / `2MO` ordinals (treated as plain weekday), RDATE.
- Multi-day all-day events show on their first day only. No event links (feed has none), no declined-state filter.
- Google refreshes the feed with a delay (often hours); the URL leaks the whole calendar if shared: reset it in
  Calendar settings. Read-only by design (no RSVP from the agenda).
