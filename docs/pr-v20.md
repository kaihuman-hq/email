# v20: speed at scale, flow, recovery

Plan `docs/plans/v20-plan.md` (study `v20-r1.md`, evaluation `v20-r2.md`, design `v20-r3.md`). Five work
packages merged in order A, B, D, C, E (`--no-ff`), then hand-over and review fixes.

## Work packages

- **WP-A: scale (database, migration 023).** List / count / search indexes; `sender_stats` and `contacts`
  tables kept by triggers (`db/stats.rs`, rebuilt at start when needed); one `GROUP BY` for container
  counts; two-phase search (ids, then snippet for the page only); SQLite pragmas + hourly `optimize`.
  Bench `server/examples/bench_db.rs`.
- **WP-B: sync reliability (migration 024).** Durable `imap_queue` for Gmail label / flag STOREs: merged
  STOREs, backoff (30 s * 4^tries), parked after 5 tries, page `/sync/problems` (retry / drop);
  keepalive + IDLE re-issue + DONE timeout; ingest parse outside the DB lock, one savepoint per
  message; SSE `resync` on `Lagged`.
- **WP-D: reader and list.** Paging (`?offset=` / `?limit=`, "more" tail, `Shift G`), message fold for
  long threads (`J` / `K`, `o`, `Shift E`), sidebar "Parked" group (Set aside, Snoozed, Scheduled, Send
  failed, Sync problems), listbox / option roles.
- **WP-C: client speed and recovery.** `?prefetch=1` + thread cache, list cache paint + morph, inlined
  thread slots, retries with a sticky Retry toast, error blocks, offline banner, no list refetch after
  own actions (`settle`), reader auto-advance and `]` / `[`, `content-visibility` on rows.
- **WP-E: settings, send checks, install.** `/settings` + `prefs` table (zoom, start view, advance, keys,
  preview, theme; synced across browsers), missing-attachment / empty-subject / bad-address check
  before send, web app manifest.

## Merge and review fixes

- `queue_ops` stores rows in `imap_queue` + `Wake` (it used the channel, so its rows could land after
  later direct inserts); a refused row holds back later parts of a split batch.
- A parked row is dropped only when a newer accepted row covers its messages and labels / flags
  (any accepted label row on the thread used to delete it); flag rows keep order by UID while an older
  row of the same kind backs off.
- Sidebar: Sync problems = `imap_queue::count_parked`; Send failed opens `/outbox/scheduled`, which now
  lists failed sends with the error and Discard; counts via `container_counts_unread` and an indexed
  needs-action count.
- Client: `state.ts` actions `settle()`; `resync` reloads the open thread too; links that load a thread
  into the pane are no longer dropped by the late-answer guard; opening a cached unread thread updates
  the counts; `/search` honours `limit` (scrolled results survive a refresh); `keys = off` swallows
  only single characters; background swaps (agenda) no longer steal focus from the list (Enter used
  to follow the agenda's "Today" link).
- Tests that read IMAP mutations from the channel now use `common::take_mutation`; a flaky Bcc
  assertion (random MIME boundary) checks header lines only.

## Numbers (mock demo + 60k bench; details `docs/plans/v20-r1.md`, "v20 result")

| Metric | Before | After |
|---|---|---|
| Enter (open thread), 1x | 53 ms, 4-5 requests | 16 ms, 0 before paint |
| `e` in the list | full list + sidebar refetch | POST + sidebar, no list GET |
| `e` in the reader | closes the reader | shows the next thread |
| `g f` second visit | 55 ms | 22 ms (cache) |
| 60k: container page + sidebar | 468 ms | 8.6 ms |
| 60k: text search (8%) | 226 ms | 11 ms |
| 60k: operator search | 80-155 ms | 5.6 ms |
| 60k: contact suggest | 64-82 ms | 1.1 ms |

## Tests

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`: clean.
- `cargo test --workspace --locked`: 750 passed (cargo-nextest and cargo-deny are not installed in the
  cloud box, so plain `cargo test`; `node scripts/deny.mjs` could not run).
- `cargo test --workspace --doc --locked`: ok. `node --test web/src/*.test.ts`: 76 passed.
  `pnpm build` (typecheck + vite): ok.
- Playwright on the merged mock demo: `web/e2e/v20-measure.mjs` (acceptance for B/C/D/E seams:
  auto-advance, no list refetch after `e`, paging with `Shift G`, unique option ids, fold 10 of 12,
  Parked group) and `web/e2e/wp-e.mjs` pass.

## Gaps

- Paging is offset-based: rows removed by own actions in the 4 s `settle` window shift the next page.
- First row visible is not faster (same load path); first-visit view switches at 4x CPU are not faster.
- MoveOut / APPEND stay on the IMAP channel (not durable); a silent server mid-command is only noticed
  by keepalive.
- Deferred to v21: reply box under the thread, Gmail Drafts sync, swipe actions, keymap remap, reader
  pool, lighter row markup, `forced-colors`.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_01SsFUkfrvAH6bk1FSimSTVL
