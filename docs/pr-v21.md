# v20 + v21: scale, sync reliability, speed, Today, search, phone, flow edges

Two rounds on one branch (`claude/eloquent-curie-njh0jh`). Each round: study (r1), evaluation (r2),
design (r3), plan, five work packages (WPs) on their own branches, then a merge with fixes, a review and a
re-measure. Plans: `docs/plans/v20-plan.md`, `docs/plans/v21-plan.md`. Numbers: `docs/plans/v20-r1.md`
"v20 result", `docs/plans/v21-r1.md` "v21 result". Per-WP notes: `docs/agents/project.md`.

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

## Numbers (mock demo, cloud box, release build, 1280x800, median of 5)

| Metric (1x / 4x CPU) | v19 | v20 | v21 (merged) |
|---|---|---|---|
| First row visible, warm | 189 / 505 ms | 219 / 843 | 208 / 805 |
| First row, cold in page, 4x, 40 ms link | - | 901 | 459 |
| `j` | 7 / 14 | 3 / 14 | 3 / 13 |
| Enter (open thread) | 53 / 91, 4-5 requests | 16 / 72, 0 before paint | 15 / 65 |
| `g a` / `g f` / `g o`, 4x | - | 192 / 250 / 408 | 130 / 176 / 292 |
| `g h` Today, 4x | - | - | 143 |
| `e` in the list | 218 / 267, full list refetch | 189 / 229, no refetch | 187 / 219 |
| `app.js` | 341 KB | 341 KB | 266 KB (+ lazy chunks) |
| List HTML per row | 2.5-2.9 KB | 2.5-2.9 KB | 0.78 KB |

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

## Tests

- `cargo fmt --check` and `cargo clippy --workspace --all-targets --locked -D warnings` are clean.
- `cargo test --workspace --locked`: 838 passed, 0 failed, 2 ignored (one 61 s frozen-server
  acceptance test). `cargo-nextest` and `cargo-deny` are not installed in the cloud box, so plain
  `cargo test` was run, and `scripts/deny.mjs` was not run. No dependency changed in v21.
- `node --test web/src/*.test.ts`: 118 passed. `pnpm build` (tsc + vite) is clean.
  `scripts/agents-index.mjs --check` passes.
- Playwright on a fresh mock demo per script: all pass.
  - `web/e2e/v21-measure.mjs` (includes the v20 smoke: fold, Parked, auto-advance; app.js < 270 KB;
    row < 1.5 KB; calendar chunk loaded once; hover actions)
  - `v21-a.mjs`
  - `v21-d-phone.mjs`
  - `v21-d-hover.mjs`
  - `v21-c-shots.mjs`
  - `v20-measure.mjs` (fold assert passes)
  - `wp-e.mjs`
- New tests from the merge fixes:
  - `outbox_resend::undo_of_a_resend_puts_the_failed_row_and_its_files_back`
  - `today::sync_state_follows_the_worker_marker`
  - `client::raw_search_sends_utf8_as_a_literal`
  - a non-ASCII Gmail search through the fake IMAP server
  - the draft key for the resend form
  - Today in the boot table

## Gaps (deferred to v22)

- Reply box under the thread (needs a composer rewrite). No Gmail Drafts sync; drafts are kept per
  browser.
- Search: no typo tolerance and no compound words. Ladder steps 2 and 4 order by recency, not bm25. Two
  common words take about 160-190 ms.
- Keymap: palette `key:` hints and `help.rs` do not read `keymap.ts` yet. No remap, no long-press menu.
- Undo send only from the toast (not `z`). Discarding a failed send does not move its thread back.
  Resent files cannot be removed in the form. Retry of "not filed" waits for the next worker pass (about
  30 s).
- Speed: `g o` at 4x is 292 ms (target 180). The warm first row at 4x stays about 800 ms on the cloud box;
  the boot fetch helps only with link latency.
- No `forced-colors` support. Unused `@cascivo/elements` CSS is not removed. Web Push cannot be verified
  headless.

🤖 Generated with [Claude Code](https://claude.com/claude-code)
