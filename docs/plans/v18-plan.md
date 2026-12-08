# v18 plan: calendar view and event management

Decisions: `v18-r2.md` (D1-D10); study: `v18-r1.md`. Four work packages, one child session each. Test first in every package;
run the CI steps of `AGENTS.md` plus `pnpm build` and `node --test web/src/*.test.ts web/src/calendar/*.test.ts` before done.

## Order

```text
step 0 (first commit of WP-A, 1 h): contract freeze  ->  WP-A backend      \
                                                        WP-B views (read)   >  parallel after step 0
                                                        WP-C pure cores     /
WP-B merged -> WP-C DOM part (editor, drag, popover actions)
WP-A merged -> WP-D (agenda, invite card, help, docs)   parallel with WP-C DOM part
```

- Step 0 = `docs/workflow-api.md` section "Calendar" (routes, `Event` / `EventInput` JSON, errors from r2 D7) and the fixture
  `web/src/calendar/fixture.json` (20 events covering the D9 seed list). WP-B and WP-C develop against the fixture; no package
  waits for the Google client.
- Shared files and their single owner (others do not touch them; ask the owner package for a line):

| File | Owner | Change |
|---|---|---|
| `server/src/web/mod.rs` | A | `pub mod calendar_routes; pub mod calendar_templates;` + `.merge(calendar_routes::router())` |
| `server/src/db/mod.rs`, `server/migrations/022_calendar.sql` | A | migration tuple (022 is the next free; 021 = outbox attachments) |
| `server/src/config.rs`, `system.toml` | A | `[calendar] public_origin`, `token_key_env`; secret name `CAL_TOKEN_KEY` |
| `server/src/web/templates.rs` (sidebar entry, icon `calendar`) | A | one link under Overview: `hx-get="/calendar"`, `href="#calendar"` |
| `server/examples/demo.rs` (+ `demo/calendar.rs`) | A | `mod calendar;`, routes on :8098, seed call |
| `web/src/main.ts`, `filters.ts` (`NAMED`), `islands/actions.ts` (`GOTO` `k`), `islands/palette.tsx` | B | imports, `initCalendar()`, hash, `g k`, palette group |
| `server/src/web/empty.rs` (`go_key`), `server/src/web/help.rs` | D | `g k`, help column |
| `docs/agents/project.md`, `docs/agents/index.md` (regenerate) | D | v18 notes |

## WP-A: backend (Google client, OAuth, cache, routes, mock)

Files (new unless marked): `server/src/calendar/google.rs` (REST client: list, get, insert, patch, delete; `GoogleError {status,
reason}`; backoff), `calendar/oauth.rs` (`SCOPE`, auth URL, PKCE, `state`, code exchange, revoke, `Secret` newtype),
`calendar/seal.rs` (AEAD seal / open), `calendar/model.rs` (`Event`, `EventInput`, Google JSON <-> model, validation),
`calendar/recur.rs` (scope this / following / all: pure planning of the calls, `UNTIL` computation), `db/calendar.rs` (account,
events, windows), `web/calendar_routes.rs`, `web/calendar_templates.rs` (shell + toolbar + connect / read-only / error states),
`migrations/022_calendar.sql`; edits: `calendar/mod.rs` (expose `access_token` for both token sources), shared files above.

Tests first:
- unit: `seal` round trip, wrong key and tampered blob fail; `oauth` URL has exactly `SCOPE`, S256 challenge, `state` verify /
  expiry / reuse / other session; `model` parses timed, all-day, multi-day, cancelled, attendee `self`, HTML description
  stripped, rejects bad zone / local time / id; `recur` plans (this, all with delta, following = patch + insert, rollback step);
  `Debug` of `Secret` prints `***`.
- `server/tests/calendar_api.rs` against an in-process axum mock of Google (pattern of `calendar/mod.rs::end_to_end_mock`):
  list fills cache and serves the second call without upstream; stale month served with `stale` then refreshed; create /
  update / delete write through and upsert; `If-Match` 412 -> 409 `changed`; `notify` absent -> `sendUpdates=none`; read-only
  (feed only) -> 409 `read_only`; not connected -> `connected:false`; 502 body carries no URL, token or upstream text.
- `server/tests/calendar_oauth.rs`: connect needs step-up; callback without / with wrong `state` -> 400; wrong granted scope ->
  refused, nothing stored; success stores a sealed row (raw column does not contain the token bytes); disconnect clears.
- `tests/mock_mode.rs`: `/calendar` serves in mock mode; the `email` binary has no mock Google.

Mock: `demo/calendar.rs` per r2 D9 (`DEMO_CAL=readonly|off`), run line added to `docs/deploy.md`.

Acceptance: with the demo, `curl` create -> list -> update -> delete round trip works; `cargo tree` shows no new crate;
`grep -ri "refresh_token\|access_token" ` over log calls finds none; r2 owner steps copied to `docs/security/owner-steps.md`
("v18 calendar"); `calendar.events.owned` verified against real Google by the owner step 6 (fallback constant documented).
Screenshots (`docs/design/v18/`): `connect.png`, `readonly-banner.png`, `error.png`.

## WP-B: views, read only (day, week, month, navigation, keys)

Files: `web/src/calendar/layout-core.ts` (`columns` overlap layout, `lanes` for all-day / multi-day, `splitByDay`,
`monthCells`, `weekRange`, DST-safe wall positions; takes `toLocal`), `dates-core.ts` (period math, titles, week numbers,
hash <-> state), `keys-core.ts` (`keyAction` per r2 D6), `store.ts` (fetch by range, month cache in memory, refetch on focus /
60 s / SSE `cal-changed`), `view.ts` (`initCalendar`, render day / week / month, selection, now-line, scroll position, popover
read-only), `keys.ts` (capture listener), `calendar.css`, `fixture.json` (from step 0); shared web files above.

Contract for WP-C (fixed in step 0): event blocks `[data-ev=<id>]`, day columns `[data-day=YYYY-MM-DD]` with `--cal-hour`
row height, month cells `[data-day]`, events `cal-select` / `cal-open` / `cal-slot` (`CustomEvent` with `{id}` or
`{day, minutes}`), `store.apply(op)` for optimistic changes and `store.revert(op)`.

Tests first (`node --test`): `layout-core.test.ts` (3-cluster columns and expansion, 15 min minimum, midnight split, 24 h ->
band, lanes across a week border, 5 vs 6 rows, DST day with a fake `toLocal`), `dates-core.test.ts` (week of year turn, Monday /
Sunday start, hash round trip), `keys-core.test.ts` (table of r2 D6; `g` and the key after it pass through; off while typing),
`filters.test.ts` (`#calendar?v=week&d=...`).

Acceptance (Playwright against the mock, `channel: 'chromium'`): `g k` opens the week with today marked and the now-line; `d` `w`
`m` `t` `j` `k` work and the hash follows; reload restores view and date; `g a` from the calendar still goes to Needs answer; `c`
in a mail view still composes; month "+n more" opens the day popover; 390 px shows Day / 3-day and month dots; light and dark;
no layout shift at `--ui-zoom` steps (1280, 1600, 2000 px).
Screenshots: `week-1440-light.png`, `week-1440-dark.png`, `day-1440-light.png`, `month-1440-light.png`, `month-1440-dark.png`,
`week-overlap-detail.png`, `month-more-popover.png`, `event-popover.png`, `day-390-light.png`, `month-390-light.png`.

## WP-C: editing (quick add, editor, drag, recurrence, invites)

Phase 1, parallel with A and B (pure, no DOM): `web/src/calendar/quickadd-core.ts` (`parseEvent`, r2 D5 grammar, English +
German names), `rrule-core.ts` (`build`, `parse`, `describe`, presets for a date), `edit-core.ts` (`EventInput` from a draft,
validation, inverse op for undo, "what happens" line, scope options for a change).
Phase 2, after B: `editor.ts` (dialog), `create.ts` (quick create popover, quick-add field + ghost block), `drag.ts` (create /
move / resize, 15 min snap, Esc), `actions.ts` (delete, RSVP, undo toast, scope dialog, notify choice; calls the D7 routes),
`editor.css`; reuses `islands/recipients.ts` for guests and the bulk confirm dialog pattern.

Tests first: `quickadd-core.test.ts` (>= 40 table rows: each grammar form, time without date rolls forward, no time = all-day,
default 60 min, date range, `every weekday`, `at` / `with`, leftovers stay in the title, garbage -> title only);
`rrule-core.test.ts` (each preset, n-th weekday of month, round trip, unknown rule -> `custom`, describe strings);
`edit-core.test.ts` (end before start, all-day exclusive end, inverse of move / edit / delete, scope list when the rule changed).

Acceptance (Playwright, mock): `q` "Lunch with ana@x.example tomorrow 12:30 at Luna" shows the preview and ghost, Enter saves,
the block appears, the mock holds the event with one attendee; drag on empty creates; drag-move and resize persist after
reload; `z` undoes each; editing one instance of the weekly series with "This event" leaves the others, "All events" moves
all, "This and following" splits; delete with guests asks send / don't send and the mock receives the matching `sendUpdates`;
`y` on the pending invitation sets accepted; a forced 412 shows "Changed elsewhere, reloaded"; a forced 502 snaps back with a
toast; read-only mode shows no edit affordances.
Screenshots: `quick-add-preview.png`, `quick-create-popover.png`, `editor-new.png`, `editor-guests-repeat.png`,
`scope-dialog.png`, `notify-choice.png`, `drag-create.png`, `undo-toast.png`, `rsvp-popover.png`, `editor-390.png`.

## WP-D: integration and docs (after A)

Files: `server/src/web/ai_routes.rs` + `ai_templates.rs` (agenda: `?tzo=` local "today", read `cal_events` when connected,
day and event links `href="#calendar?v=day&d=..."`; invite card: "Show in calendar" link by `ical_uid` / date), `web/src/`
small agenda glue (send `tzo`, htmx `hx-vals`), `empty.rs`, `help.rs`, `docs/workflow-api.md` (final "Calendar" section),
`docs/deploy.md`, `docs/security/owner-steps.md`, `docs/agents/project.md` (v18 note + gaps), regenerate `docs/agents/index.md`.

Tests first: `tests/ai_routes.rs` (agenda with `tzo=-600` / `+720` picks the local day; agenda from cache when connected;
links present), `ai_templates` unit tests (invite card link), help text lists the calendar keys.
Acceptance: sidebar agenda matches the calendar's today in a non-UTC zone (Playwright `timezoneId: 'Pacific/Auckland'`);
clicking an agenda event opens the day view on that event; `?` shows the Calendar column; `node scripts/agents-index.mjs`
leaves no diff.
Screenshots: `agenda-linked.png`, `invite-card-link.png`, `help-calendar.png`.

## Whole-feature checks (last package to merge runs them)

1. CI steps green; `pnpm build`; all node tests.
2. Mock walk-through of every screenshot above in light and dark, stored in `docs/design/v18/` with `docs/design/v18.md`
   listing file -> state.
3. Real account smoke by the owner after the r2 owner steps: connect, create an event with one guest (invitation mail
   arrives, event shows on the phone), move it on the phone (appears here within 60 s or on focus), delete with notify.
4. Secrets: `git grep -n "GOCSPX\|ya29\.\|1//"` empty; logs of a demo session contain no token or `Authorization`.

Known gaps to record in `project.md`: primary calendar only; no reminders editing; no free/busy; no offline edits; "following"
is two calls (not atomic); push from Google absent (60 s poll while visible); feed-only mode is read-only and keeps the v15
recurrence limits.
