# v20 plan: speed at scale, flow, recovery

Study `v20-r1.md`, evaluation `v20-r2.md`, design `v20-r3.md` (sections D1-D5 are binding).
Five work packages, one branch each (`claude/v20-wp-a` ... `-e`), merged by the parent into one PR.
Base: `main` at `bbd1da3`. Next free migration: 023.

## Rules for every WP

- Test first (failing test, then code). Run the CI steps of `AGENTS.md` before the branch is done
  (`cargo test` when nextest / deny are not installed; say so). Web logic: `node --test web/src/*.test.ts`.
- Touch only the files listed under "Files". A needed change in another WP's file: write it in the
  hand-over note, do not make it.
- Hotspots (`web/src/app.css`, `server/src/web/templates.rs`, `server/src/web/routes.rs`,
  `server/src/web/mod.rs`, `web/src/islands/keys.ts`, `web/src/islands/actions.ts`, `web/index.html`,
  `docs/agents/project.md`, `docs/workflow-api.md`, `Cargo.toml` / `Cargo.lock`): only the owner named
  below edits them, others append at the marked place only. New CSS goes in a new file per WP
  (`web/src/v20-<wp>.css`, imported at the end of the import list), not in `app.css`.
- Each WP appends ONE bullet at the end of the v-notes in `docs/agents/project.md` ("v20 WP-x: ...") and
  one section at the end of `docs/workflow-api.md`. The parent resolves merge conflicts (keep both).
- Screens: `DEMO_MOCK=1 cargo run -p email-server --example demo`, Playwright, `deviceScaleFactor: 2`,
  light + dark, saved to `docs/design/v20/<wp>-<name>.png`.
- Merge order: A, B, D, C, E (C and E read contracts that A / B / D provide; all degrade without them).

## Contracts between WPs

| Contract | Provider | User | Without the provider |
|---|---|---|---|
| SSE event `resync` | B | C | never sent; no effect |
| `GET /sync/problems` count in the sidebar | B | D | D shows no entry when the table is missing |
| `GET /threads/{id}?prefetch=1` (no mark read) | C | C | - |
| localStorage `pref:advance`, `pref:keys` | E | C | C uses defaults `next`, `on` |
| `html[data-zoom]` | E | E | - |
| `db/` function signatures | A | all | unchanged by A |

## WP-A: scale (database) · migration 023

Scope: D1. Indexes, `sender_stats`, `contacts`, single-query sidebar counts, two-phase search, pragmas.

Files: `server/migrations/023_scale.sql`; `server/src/db/{mod,threads,sender_counts,categories,contacts,
delete_log,filters,search,workflow,zero}.rs`, `server/src/db/categories/*`; new `server/src/db/stats.rs`;
`server/src/main.rs` only for the `stats::rebuild` call at start (one line; B also edits `main.rs`:
A adds after DB open, B edits the IMAP start); new `server/tests/scale.rs`;
new `server/examples/bench_db.rs` (builds the 60k synthetic DB, prints timings).

Tests first:
- `stats::rebuild` equals the old scans (`sender_counts`, `wrote_to`, suggest order) on demo data; ingest
  and purge keep the tables equal to a fresh rebuild.
- Each rewritten query returns the same rows as the old one (keep the old functions under `#[cfg(test)]`).
- `EXPLAIN QUERY PLAN` tests: container list, counts, unread filter, operator search use the new
  indexes (assert the index name; no `SCAN threads` / `SCAN messages`).
- Search: same ids and order as before for text, operators, `sort:`; snippet only for returned rows.

Acceptance:
- `cargo run --release -p email-server --example bench_db`: container page queries + sidebar under 50 ms
  at 60k threads; text search (8% hit rate) under 40 ms; suggest under 2 ms. Paste the table in the PR.
- Mock demo unchanged to the eye: screenshots of Needs answer, Overview, `/categories`, search
  `from:github` match the baseline (`a-*.png`).

## WP-B: sync reliability (IMAP) · migration 024

Scope: D2. Durable command queue with retry and merged STOREs, liveness, `resync`, ingest outside the
lock, start order.

Files: `server/migrations/024_imap_queue.sql`; new `server/src/db/imap_queue.rs` (+ one `mod` line in
`db/mod.rs`, append only); `server/src/imap/{sync,client,mod}.rs`; `server/src/main.rs` (IMAP start);
`server/src/web/routes.rs` ONLY `queue_imap` and the `Lagged` arm; new `server/src/web/sync_routes.rs`
(+ route lines in `web/mod.rs`, append only); `server/Cargo.toml` (`socket2` pin);
new `server/tests/imap_queue.rs`.

Tests first:
- Queue survives a restart (insert, reopen DB, worker drains); a full channel loses nothing.
- `merge_queue` (pure): equal label deltas merge into one UID set; order per thread is kept; opposite
  ops on one thread do not merge across each other.
- NO / BAD: backoff schedule, parked after 5 tries, visible in `GET /sync/problems`; retry / drop work.
- `refresh` skip set comes from the table (existing `moved_*` tests still pass).
- `Lagged` produces a `resync` event (channel of capacity 2 in the test).
- Ingest of one message = one transaction (count commits with a hook); parse is not under the lock.

Acceptance:
- Fake IMAP server test: "Delete all" of 200 threads = at most 4 STOREs (now 400).
- Killing the fake server socket without FIN: reconnect within 2 min.
- Mock demo: `DEMO_SYNC_PROBLEM=1` seeds one parked row; screenshot `b-sync-problems.png`.

## WP-C: client speed and recovery

Scope: D3. Prefetch + thread cache, list cache, one request per open, no refetch after own actions,
retry + restore, error states, auto-advance and `[` `]`, compression, `content-visibility`.

Files (owner of `actions.ts`, `keys.ts`, `live.ts`, `main.ts`, `motion.ts`): `web/src/islands/
{actions,keys}.ts`, `web/src/{live,main,motion}.ts`; new `web/src/{thread-cache,thread-cache.test,
prefetch,list-cache,net,net.test,advance-core,advance-core.test}.ts`, `web/src/v20-c.css`;
`server/src/web/routes.rs` ONLY the `thread` handler; `server/src/web/templates.rs` ONLY the slot lines
of `thread_view` (invites / state / unsub, around 1483-1525); `server/src/web/mod.rs` (compression layer,
asset headers); `server/Cargo.toml` + `Cargo.lock` + `THIRD_PARTY_LICENSES.md` (`node scripts/licenses.mjs`);
`web/index.html` help rows for `]` `[`; new `server/tests/thread_prefetch.rs`.

Tests first:
- `?prefetch=1` returns the fragment and leaves `unread_count`; a normal GET marks read; the fragment
  contains invite / state / unsubscribe markup with no `hx-trigger="load"` for them.
- `thread-cache`: TTL, size cap, invalidation by id. `net`: retry on network error / 502-504 only,
  3 tries, no retry on 4xx. `advance-core`: next / previous / list, last row, stack borders.
- Responses carry `content-encoding` for HTML fragments and not for `/events`.

Acceptance (Playwright on the mock demo, numbers in the PR next to the R1 baseline):
- `j` then Enter with a warm cache: 0 requests before paint, at most 2 after (mark read, AI).
- `e` in the reader: the next thread is shown, no key in between; 20 mails = 20 keys.
- `e` in the list: 1 POST + 1 sidebar GET, no list GET within 3 s (now 5 requests).
- Server stopped: `e` shows the sticky toast, the row returns; server back + Retry: it goes.
- `g f` after a first visit paints from cache in under 16 ms at 1x CPU.
- Screens: `c-error-list.png`, `c-offline-banner.png`, `c-retry-toast.png`.

## WP-D: reader and list

Scope: D4. Paging, message fold + `J` / `K`, sidebar "Parked" group, list roles.

Files (owner of `templates.rs` except C's slot lines, and of `list.ts`): `server/src/web/templates.rs`
(list tail, `thread_view` message loop, sidebar, row attributes); `server/src/web/routes.rs` ONLY
`container`, label / needs-action list handlers and `sidebar`; `server/src/web/search_templates.rs` +
the search handler; `server/src/db/{thread_state,outbox}.rs` (count functions, append only);
`web/src/list.ts`; new `web/src/{fold,fold-core,fold-core.test,more}.ts`, `web/src/v20-d.css`;
`web/index.html` help rows (`J` `K`, `Shift E`, `Shift G`); new `server/tests/{paging,fold}.rs`;
demo: `server/examples/demo/extra.rs` (a 12-message thread, 250 threads in Done).

Tests first:
- `?offset=100` returns rows 101-200 and a `li.more` only when more exist; no duplicate ids across two
  pages; head count is the full total; stacks do not split across the page border (a stack belongs to
  the page of its newest thread).
- `fold-core`: under 4 messages nothing folds; unread and last never fold; folded markup has no `srcdoc`.
- Sidebar: Parked entries with counts; "Send failed" / "Sync problems" absent at zero.
- Rows have `role=option`, unique `id`, one `aria-selected=true`.

Acceptance:
- Mock demo, Done: scroll to the end loads page 2 and 3; `Shift G` lands on the last row.
- 12-message thread: 10 folded, opens under 100 ms at 4x CPU; `J` / `K` walk, `o` opens, `Shift E` all.
- Screens: `d-fold.png`, `d-more.png`, `d-parked.png` (light + dark); axe run on the list: no role errors.

## WP-E: settings, send checks, install

Scope: D5.

Files: new `server/src/web/settings_routes.rs`, `server/src/db/prefs.rs` (+ `mod` / route lines,
append only); new `web/src/{settings,send-core,send-core.test}.ts`, `web/src/islands/send-check.ts`,
`web/src/v20-e.css`; `web/src/islands/composer.ts` (submit hook); `web/src/filters.ts` (`NAMED`:
`settings`); `web/public/{manifest.webmanifest,theme-init.js}`; `web/index.html` (manifest link, help
row `g p`); append-only single lines in hotspots: `GOTO` `p` in `actions.ts`, sidebar "Settings" entry
in `templates.rs`, palette entry; new `server/tests/settings.rs`.

Tests first:
- `prefs`: defaults, round trip, unknown keys ignored, invalid values rejected (400), CSRF as other POSTs.
- `/prefs.json` needs a session; `/settings` renders current values.
- `send-core`: attachment words (en + de) outside quote and signature; empty subject; bad address.
- `filters.test.ts`: `#settings` opens the page.

Acceptance:
- Change zoom to 1.15: applied without reload flash; second browser context shows it after reload.
- `keys` off: `e` does nothing, Ctrl/⌘ K still opens the palette.
- Compose "see attached" with no file: dialog; Enter sends, Esc returns with focus in the body.
- Chrome offers "Install"; screens `e-settings.png`, `e-send-check.png` (light + dark).

## After the merge (parent)

- Re-run the R1 measurements (scripts: Playwright + `bench_db`) and add a "v20 result" table to
  `v20-r1.md`: before / after for first row, thread open, `e`, view switch, 60k page + sidebar.
- One project.md pass: keep the five WP bullets, add deferred items: reply box under the thread, Gmail
  Drafts sync, swipe actions, keymap remap, reader pool, lighter row markup, `forced-colors`.
