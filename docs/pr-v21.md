# v20 + v21 + v22 + v23: scale, sync, speed, Today, search, phone, flow edges, reply under the thread, server drafts, paging and loose ends

Four rounds on one branch (`claude/eloquent-curie-njh0jh`). Each round: study (r1), evaluation (r2),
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

## Tests (after the v23 merge)

- `cargo fmt --check` and `cargo clippy --workspace --all-targets --locked -D warnings` are clean.
- `cargo test --workspace --locked`: 860 passed, 0 failed, 2 ignored (859 with `web/dist` moved away; CI
  has no web build). `cargo-nextest` / `cargo-deny` are not installed in the cloud box, so plain
  `cargo test`; `scripts/deny.mjs` not run (no dependency changed in v22 or v23). Doc tests pass.
- `node --test web/src/*.test.ts`: 145 passed. `pnpm build` clean. `scripts/agents-index.mjs` clean.
- Playwright, fresh mock demo per script (debug build): all 14 scripts pass except `v23-b` `g z` 533 ms
  (target 500, release-build target) and `calendar-edit` (hardcoded date, pre-existing). Table:
  `docs/plans/v23-r1.md`, "v23 result".

## Owner steps

- None new. Migrations 023-027 run at start (v23 adds none; next free 028); first start after deploy
  rebuilds `sender_stats` / `contacts` once. Deploy as usual (`docs/deploy.md`); merge with auto-merge
  after review.

## Gaps

- Drafts: no attachments, no Gmail Drafts sync, two devices at once = last writer wins; an SSE resync
  drops an open inline form (draft kept); undo after send-and-Done does not reopen the full editor (R1).
- Search: compounds only as two parts (no suffix match: `Nummer` does not find `Kundennummer`); `best` ranks the newest
  10000 matches of very common words (fix WP-3).
- Keymap: `help.rs` does not read `keymap.ts` (palette hints are checked by a test). No remap.
- Paging: an optimistic removal that keeps the thread in the list (To do / snooze from Done) or an undo
  still lowers the next tail offset by one (one row repeats); zen tails are not loaded by `Shift G`;
  keyset paging left for later.
- Gmail star: unpins only when one sync batch covers every message; a STORE finishing during a
  CHANGEDSINCE fetch can echo a stale unpin. Retry of "not filed" may overlap the worker's own pass.
- Boot flake C8: on a boot-painted Done list about 1 load in 6-10 ends without cursor (`main.ts` boot
  paint); `calendar-edit.mjs` hardcodes 2026-12-15. Resent files cannot be removed in the form.
- Speed: no Chrome profile taken; startup modules still evaluated eagerly. Prefetched views can be up to
  the last refresh old (painted, then morphed).
- No `forced-colors` support. Unused `@cascivo/elements` CSS is not removed. Web Push cannot be verified
  headless.

🤖 Generated with [Claude Code](https://claude.com/claude-code)
