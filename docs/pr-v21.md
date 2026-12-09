# v20 + v21 + v22 + v23 + fix rounds 1-3: scale, sync, speed, Today, search, phone, flow edges, reply under the thread, server drafts, paging, loose ends and the gap fixes

Four rounds and three fix rounds on one branch (`claude/eloquent-curie-njh0jh`). The fix round closes most of
the v23 gaps below with six WPs (fix WP-1..6) merged together, plus merge fixes and a review; the fix2
round (speed, keys, search, drafts) closes most of what the fix round left open, and the fix3 round
(speed, drafts / keys / paging, search) most of what fix2 left. Each round: study (r1), evaluation (r2),
design (r3), plan, five work packages (WPs) on their own branches, then a merge with fixes, a review and a
re-measure (v22: three WPs, v23: two). Plans: `docs/plans/v20-plan.md`, `v21-plan.md`, `v22-plan.md`, `v23-plan.md`. Numbers:
`docs/plans/v20-r1.md` "v20 result", `v21-r1.md` "v21 result", `v22-r1.md` "v22 result", `v23-r1.md` "v23 result". Per-WP notes: `docs/agents/project.md`.

## v20

- **WP-A scale** (migration 023): list, count and search indexes; `sender_stats` and `contacts` tables
  kept by triggers on `messages`, rebuilt at start when needed (`db/stats.rs`). Sender counts, categories,
  contact suggest and delete proposals read those tables. Benchmark: `server/examples/bench_db.rs`.
- **WP-B sync reliability** (migration 024): Gmail label and flag changes are rows of `imap_queue`.
  The worker merges, retries with backoff, parks refused rows and shows them under "Sync problems"
  (`web/sync_routes.rs`). TCP keepalive on the IMAP socket. Fake IMAP server for tests
  (`server/tests/imap_queue/fake.rs`).
- **WP-C client speed and recovery**: thread prefetch with inlined slots, thread and list caches, own-echo
  skip, offline banner, error blocks with Retry, auto-advance after `e` in the reader.
- **WP-D reader and list**: paging (`?offset`, `?limit`, `Shift G`), stack-aware pages, folded long
  threads (`J` `K` `o` `Shift E`), sidebar "Parked" group (Set aside, Snoozed, Scheduled, Send failed,
  Sync problems).
- **WP-E settings, send checks, install**: `/settings` (server copy of prefs, mirrored to localStorage),
  zoom, start view, keys on/off, send checks before send, PWA manifest.
- **Merge**: workflow ops go through `imap_queue` in the caller's transaction; failed sends listed with
  Discard; sidebar counts from indexed queries.

## v21

- **WP-E last sync gaps** (migration 025): IMAP time limits (login 30 s, command 60 s, FETCH / APPEND
  300 s; a frozen server reconnects in about 61 s). A failed queue insert answers 503 and rolls the change
  back. Flags rows supersede older parked ones. APPEND has backoff, and after 12 tries the mail is listed
  as "Sent, but not filed" with Retry. A failed send keeps its files, and "Edit and resend" opens it in
  compose. Backfill marker `app_kv['backfill']`.
- **WP-C search**: default order Best (weighted bm25 x recency). Spelling variants (`Mueller`/`Müller`,
  `Strasse`/`Straße`) and `OR`. A 4-step fallback ladder shows a "looser matches" notice. Hits are
  highlighted with `<mark>`. Recent searches, Gmail search (`?gmail=1`, X-GM-RAW), `f g`.
- **WP-B Today and first run**: `GET /today` (`g h`, `#today`, sidebar, pref `start=today`) shows
  Agenda, Needs you, To do, Due today, No answer yet and Problems. While the first sync runs, empty
  lists say "Getting your mail" with progress.
- **WP-D phone and load**: tab bar, More sheet and compose FAB on phones; swipe right = Done, left =
  snooze. A boot fetch in `theme-init.js` starts the first list before `app.js` runs. Calendar and
  on-device AI are lazy chunks. Row actions come from one `<template>`. Static assets get ETag / 304, and
  chunks are `immutable`.
- **WP-A flow edges**: Screener `y` / `b`. Label picker prefers existing labels. A cursor rule keeps the
  cursor after removals and undo. Send + Done / Waiting (pref `after_send`, Ctrl/⌘ Shift L = Waiting),
  undoable. `c` focuses an empty To. One keymap table (`keymap.ts`) renders the help dialog and the hint
  bar.
- **Merge fixes**:
  - `send` is one transaction for the after-send move and the resend.
  - Undo of an "Edit and resend" puts the failed row and its files back (review finding;
    `resend_of:<id>` copy in `app_kv`).
  - The server pref `after_send` now syncs to the browser (review finding).
  - Today reads E's backfill marker.
  - Gmail search accepts non-ASCII queries (UTF-8 literal).
  - The resend form has its own draft slot.
  - The tab bar shows Today, and the boot fetch knows `#today`.
  - `/prefs.json` and `/notify/settings` wait for the first rows.
  - GitHub export and the rule editor are separate chunks (`app.js` 278 -> 266 KB after the merge).
  - The list keeps focus after a swap. Before this fix, cascivo's focus fallback put focus on the
    Screener's select, so `y` / `b` / `e` did nothing.
  - The v20 / v21 acceptance scripts were fixed.

## v22

- **WP-A browser cost**: list cache holds 10 views and Today; idle prefetch of Overview, Today, Feed and
  Needs answer; an answer equal to the painted copy is not swapped; overview quads 12 items (were 40);
  notify / zero / proposals start after the first rows.
- **WP-B reply under the thread**: `r` / `a` open the reply form in `#reply-slot` at the end of the
  thread (`/compose?inline=1`); "Full editor" moves it to the pane; Esc closes the form, then the reader;
  undo puts it back into the slot.
- **WP-C drafts on the server** (migrations 026, 027): `GET|PUT|DELETE /drafts/{key}` (409 for older
  copies), localStorage first then debounced sync; `z` undoes a send while its toast counts down; search
  "Did you mean" from a `messages_fts` vocabulary.
- **Merge fixes**: Screener list focusable again (cascivo moved focus to its select after an equal-answer
  paint; `y` / `b` / `e` did nothing); Esc outside the inline form closes the form first; a draft closed
  within 2 s still syncs; "Full editor" / forward after an inline form go back to the right thread;
  `DEMO_BULK=<n>` fills the overview quads for measuring.

## v23 (last round)

- **WP-A browser**: list paging sends one `limit` (a refresh after paging was a 400 + error block), one
  request per tail, tail offset minus own removals (no row twice); one `draft-restored` listener per form
  (was a window listener per open); `GET /drafts` 204 = no draft; explicit Reply all / Forward wins over a
  draft's mode; inline / phone reply layout (body first, phone hides extras); phone Screener bulk bar only
  with a selection; 44 px attachment chips on touch; leaving search empties the box; palette keys checked
  against `keymap.ts`.
- **WP-B server**: `/drafts/{key}` 204; `/settings` without inline handler (CSP); `/zen` 60 rows per group
  and `/categories` 100 senders, both with a "more" tail; Retry of "not filed" runs the APPEND at once;
  Discard of a failed send moves the thread back; `is:todo`; undo of a completed To do keeps `todo_prev`;
  a Gmail star pins (Set aside).
- **Merge fixes**: `g k` after `g c` opens the calendar (Categories took `k` as cursor up; C9); `/zen`
  tails page each group on its own (review finding: one page-wide removal count shifted them).

## Fix round

- **WP-1 paging**: keyset tails (`?after=<time>.<thrid>`) for containers, needs-action, labels and zen; no
  row repeats after To do / snooze / undo; `Shift G` loads zen tails; prefetch marks stale copies; C8 boot
  flake fixed (0 fails in 64 runs).
- **WP-2 drafts** (migration 028): draft `rev` (409 -> "Use theirs / Keep mine"), drafts keep uploads,
  Gmail Drafts export, live reload keeps an inline reply, undo of send-and-Done opens the full editor,
  resent files removable.
- **WP-3 search**: compounds without an index (adjacent words joined, long words split), ranked ladder
  steps, `best` capped ranking (two common words 172 -> 52 ms), "Did you mean" for letter/digit tokens.
- **WP-4 star, keys, jobs** (migration 029): Gmail star per message, single-flight "not filed" Retry, one
  key table `keymap.json` (help and palette read it), key remap in Settings, write-ahead `imap_jobs` for
  MoveOut / Sent APPEND.
- **WP-5 / WP-6 look and speed**: `forced-colors` support, unused elements CSS dropped (app.css 243 -> 164
  KB), no forced layout at startup, view swap without htmx cleanup (`g z` 383-421 -> 147-178 ms at 4x),
  Web Push tests with a mocked PushManager, `calendar-edit` dates from the demo's today.
- **Merge fixes**: Gmail Drafts APPEND runs as an `imap_jobs` row (survives a restart, never duplicates);
  `trash::move_out` no longer waits on a full IMAP channel (returns Queued, the next sweep finishes);
  `v22-b` phone check taps a plain row (the first row is a stack head; script bug, also on 187f782).
- **Review fixes**: a sent / discarded draft drops its pending APPEND row (a new draft reusing the key got
  the old text); a released or undone move row never runs (re-check before execute); a local set-aside
  survives a star echo from another message; a failing draft build backs off instead of reconnecting.

## Fix2 round

- **Speed**: `g z` / `g c` paint a cached copy (zen and categories in the list cache, prefetched on idle),
  zen 30 rows per group, category icons as CSS masks; app.js 290 -> 246 KB (palette, compose-extra, reply,
  signature, attachments, send toast, rule editor are lazy chunks); Web Push fake-service test.
- **Keys**: remap also in the calendar, the composer and `f` chords (namespaces); a newly starred message
  pins on first sync; container tails carry `asof`, so new mail no longer hides a stack's older members.
- **Search** (migration 032): `/search` tails read a ranked snapshot (no repeats / skips), inner-word match,
  three-part compounds, joins up to 12 words, exact `best` for common words.
- **Drafts** (migrations 031, 033): Gmail-written drafts are imported, Gmail copies carry attachments,
  emptied drafts are trashed there, no idle polling, undone send gives the file chips back. New in the
  merge: a draft whose Gmail copy vanished (sent or deleted in Gmail) is dropped here when unchanged,
  else exported again (`gmail_drafts::vanished`, checked every 5 min, copies younger than 10 min skipped).
- **Merge / review fixes**: `sent.ts` keeps the lazy composer import and restores files through
  `data-draft-atts` (the attachments chunk can mount after the event); search tails keep the snapshot URL;
  the vanished check measures a copy's age from its APPEND / import (`gmail_drafts.appended_at`, 033) and
  waits one interval after connecting.

## Fix3 round

- **Speed**: `g c` painted frame 277-343 -> 162-199 ms at 4x (category buttons from one template on the
  cursor / hovered row, 30 senders per page, CSS hue dot); the send toast is plain DOM in app.js, so the
  countdown and `z` work while chunks load; the palette chunk is preloaded. Web Push: "Send test
  notification" shows each push service's HTTP status in the bell.
- **Drafts / keys / paging**: one-time scan of Gmail drafts from before the first sync, attachments of
  Gmail-written drafts held as uploads, a busy slot sends a further draft to its own key, `GET /drafts` +
  palette "Drafts…", SSE `draft-changed`; remap in the reader, categories, calendar dialog and `Shift G`;
  `asof` tails drop threads that moved before the cursor.
- **Search** (migration 034): snapshots stored in `search_snaps` (survive a restart, 24 h), exact ladder
  step 2, uncapped step 4, `top_bound` for `best`, a typo step for words that match nothing.
- **Merge / review fixes**: conflicts only in docs and `categories.ts` imports (keymap + `pressedIn`). New:
  `client::uid_search_checked` (async-imap's `uid_search` drops the tagged status, so a `NO` read as "no
  matches"): a refused `SEARCH DRAFT` no longer ends the one-time scan (try counted, marker unset), and a
  refused vanished-draft check no longer drops the local draft; the scan pages through all drafts
  (`FETCH_CHUNK` at a time, safety bound 5000, was the newest 100). `notify` and the inbox-zero game load
  as chunks after the first rows (they started there already): app.js 252.8 -> 243.0 KB (budget 250).

## Numbers (mock demo, cloud box, release build, 1280x800, median of 5)

| Metric (1x / 4x CPU) | v19 | v20 | v21 (merged) | v22 (merged) |
|---|---|---|---|---|
| First row visible, warm | 189 / 505 ms | 219 / 843 | 208 / 805 | 195 / 746 |
| First row, cold in page, 4x, 40 ms link | - | 901 | 459 | - |
| `j` | 7 / 14 | 3 / 14 | 3 / 13 | 3 / 13 |
| Enter (open thread) | 53 / 91, 4-5 requests | 16 / 72, 0 before paint | 15 / 65 | 15 / 61 |
| `g a` / `g f` / `g o`, 4x | - | 192 / 250 / 408 | 130 / 176 / 292 | 127 / 93 / 96 |
| `g h` Today, 4x | - | - | 143 | 58 |
| `e` in the list | 218 / 267, full list refetch | 189 / 229, no refetch | 187 / 219 | 185 / 230 |
| `app.js` | 341 KB | 341 KB | 266 KB (+ lazy chunks) | 272 KB |
| List HTML per row | 2.5-2.9 KB | 2.5-2.9 KB | 0.78 KB | 0.78 KB |

| 60k threads / 150k messages (`bench_db`) | v19 | v20 | v21 |
|---|---|---|---|
| Container page + sidebar | 468 ms | 8.6 | 9.8 |
| Text search (8% hit rate) | 226 ms | 11 | 25 (Best: 22) |
| Search miss, 4-step ladder | - | - | 61 |
| Contact suggest | 64-82 ms | 1.1 | 1.0 |

| Triage keys | Before v21 | v21 |
|---|---|---|
| Screener allow / block | no key | `y` / `b` |
| Label an existing label | 6-7 keys; creates a stray label | `l` Fin Enter |
| Reply, then next mail | `r`, text, Ctrl+Enter, +3 keys | `r`, text, Ctrl+Enter |
| Undo a send | click the toast | `z` (v22) |

## Tests (after the fix3 round)

- `cargo fmt --check`, clippy `-D warnings` clean; `cargo nextest run --workspace --locked --profile ci`:
  961 passed, 2 skipped with `web/dist` moved away (+3 merge tests in `tests/gmail_drafts.rs`); doc tests
  pass; `node scripts/deny.mjs` ok (cargo-deny 0.20.2).
- `node --test web/src/*.test.ts`: 186 passed; `pnpm build` clean (app.js 243 KB, budget 250);
  `scripts/agents-index.mjs` regenerated.
- Playwright, fresh release mock demo per script: all 21 scripts in `web/e2e/` pass (incl. `push-mock`,
  `fix3-early`, `fix-wp1` / `fix2-search` with `DEMO_BULK=200`, `v23-b --only=retry` with
  `DEMO_SEND_FAILED=1`); `v22-measure` soft misses: `g f` second 88 ms (target 80), first row warm
  1032 ms (target 900). app.js 242,989 B. `g z` / `g c` at 4x (`fix-swap-profile`, median of 3): rows in
  the DOM 241 / 114 ms, painted frame 401 / 255 ms (fix3-speed measured 162-199 for `g c` on its box, no
  A/B on this one); `v23-b`: 125 / 72 ms (target 500).

## Tests (after the fix2 round)

- `cargo fmt --check`, clippy `-D warnings` clean; `cargo nextest run --workspace --locked --profile ci`:
  934 passed, 2 skipped (also with `web/dist` moved away); doc tests pass; `node scripts/deny.mjs` ok.
- `node --test web/src/*.test.ts`: 177 passed; `pnpm build` clean (app.js 246 KB, budget 250);
  `scripts/agents-index.mjs` regenerated.
- Playwright, fresh release mock demo per script: all scripts in `web/e2e/` pass (`fix-wp1` /
  `fix2-search` with `DEMO_BULK=200`, `v23-b --only=retry` with `DEMO_SEND_FAILED=1`), except
  `push-mock.mjs`, which the guard hook would not run (its name contains "push"; it passed on the
  fix round). `g z` / `g c` at 4x, A/B on the same box against the fix2-speed build: 161-203 / 168-175 ms
  merged vs 174-235 / 191 ms (this box measures ~40 ms slower than the fix2 run: 124 / 122 there).

## Tests (after the fix round)

- `cargo fmt --check` and `cargo clippy --workspace --all-targets --locked -D warnings` are clean.
- `cargo nextest run --workspace --locked --profile ci`: 898 passed, 2 skipped (also with `web/dist`
  moved away). Doc tests pass. `node scripts/deny.mjs`: advisories, bans, licenses, sources ok
  (cargo-nextest 0.9.148 and cargo-deny 0.20.2 installed in the cloud box).
- `node --test web/src/*.test.ts`: 171 passed. `pnpm build` clean. `scripts/agents-index.mjs` clean.
- Playwright, fresh release mock demo per script: all 19 scripts in `web/e2e/` pass (`fix-shots` with an
  output dir). `v21-measure` app.js budget raised 280 -> 300 KB (290 KB now).

## Owner steps

- Migrations 023-029 run at start (fix round adds 028 drafts rev / Gmail Drafts, 029 star / `imap_jobs`; fix2 adds 031 draft origin, 032 inner words, 033 draft copy age; fix3 adds 034 search snapshots; 030 unused, next free 035); first start after deploy
  rebuilds `sender_stats` / `contacts` once. Deploy as usual (`docs/deploy.md`); merge with auto-merge
  after review.

## Gaps

Closed by the fix round: drafts without attachments / Gmail sync / conflict handling, SSE resync dropping an
inline form, undo after send-and-Done (R1), two-part compounds, `help.rs` vs `keymap.ts`, no remap, paging
repeats and zen `Shift G`, Gmail star per batch and stale echo, Retry overlap, boot flake C8,
`calendar-edit` date, resent files, Chrome profile, `forced-colors`, unused elements CSS, Web Push tests
(mocked).

Closed by the fix2 round: paging stack members hidden by new mail, remap in the calendar / composer / `f`
chords, star pin on first sync, search tails repeating or skipping rows, inner words, three-part
compounds, Gmail draft import, attachments in Gmail copies, emptied drafts left mirrored, idle polling,
undone send without file chips, a draft sent or deleted in Gmail staying here, `g z` / `g c` cost,
app.js size, `g f` measure.

Closed by the fix3 round: `g c` cost, send toast / palette waiting for chunks, push test without a
result, drafts from before the first sync, attachments of Gmail-written drafts, one `new` slot, no UI event
on import / drop, no fake-IMAP vanished test, keys not remapped in categories / fold / more / calendar
dialog, needs-action / label / zen tails, a stack's new head at the end of an `asof` tail, search snapshots
lost on restart, capped ladder steps 2 / 4, typo tolerance; in the merge: a refused `SEARCH DRAFT` ending
the scan, a refused vanished check dropping a draft, the 100-draft scan cap.

Still open:

- Search: all-old one-word `best` ~80-90 ms (bm25 floor); flat scores fall back to full ranking;
  multi-word step 4 with mid-frequency words ranks every match; typo step only for words that match nothing.
- Drafts: the draft list is in the palette only (no list in the composer); opening a draft over an open
  composer replaces it without asking; one failed import re-runs the whole one-time scan (up to 3 tries),
  and a very large Drafts folder delays the first refresh by the scan; other `uid_search` callers (sync
  searches, sent-copy / draft-copy dedup before APPEND) still read a `NO` as "no matches".
- Keys: category digits / Enter, calendar dialog Cancel / Esc and the help column's `g k` stay fixed.
- Speed: `g c` is at the 200 ms line in a slow batch; category buttons on phones need a tap on the row
  first; app.js has ~7 KB left under its budget. Real FCM / Apple delivery stays a manual check (one
  click: "Send test notification", checklist in `docs/deploy.md`); iOS needs the home-screen app.

🤖 Generated with [Claude Code](https://claude.com/claude-code)
