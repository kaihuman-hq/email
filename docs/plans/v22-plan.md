# v22 plan: browser cost, reply under the thread, drafts on the server

Study `v22-r1.md`, evaluation `v22-r2.md`. Three work packages (WPs), each about 60-75 min for one
implementer session, each on its own branch from `claude/v22-study`. Rules: test first, CI steps of
`AGENTS.md`, `node --test web/src/*.test.ts`, `pnpm build` in `web/`, a fresh mock demo per e2e
script. Next free migration: 026 (025 is the last).

Merge order: C, B, A. C has the migration and server routes. B changes the reply path that C's
draft keys feed. A goes last because its measure script checks the merged state.

## WP-A: browser cost of views and load

Files: `web/src/main.ts`, `web/src/list-cache.ts`, `web/src/after-paint.ts`, new
`web/src/view-prefetch.ts` + `view-prefetch-core.ts`, `server/src/web/overview.rs`,
`web/src/v22-a.css`, new `web/e2e/v22-measure.mjs` (copy of `v21-measure.mjs` + long-task and
node-count checks). No migration.

1. `list-cache.ts`: `today` is cacheable (key without `tzo` changes: use the full URL); size 6 -> 10.
2. `view-prefetch.ts`: after first paint (`after-paint.ts`), on idle, fetch `/overview`,
   `/today?tzo=`, `/containers/feed`, `/containers/needs-answer` (not the current view) into the
   list cache. Again on `mail-changed` / `list-stale`, at most once per 10 s, only when
   `document.visibilityState === 'visible'`. Pure part (what to fetch, throttle) in the core file.
3. `main.ts`: when the answer text equals the painted copy, cancel the swap (no morph).
4. `overview.rs`: 12 top-level items per quad (was 40), read 60 threads (was 200); "All N" stays.
   CSS: `.quad` gets `content-visibility: auto` with `contain-intrinsic-size`.
5. Startup: take one Chrome profile at 4x (note the top 5 functions in the PR text). Move the init
   of view modules that are not on screen (overview, today, zen, zero, notify, settings page,
   proposals) behind `after-paint.ts`. Keys and list stay eager.
6. Stretch: build `app.css` without unused `@cascivo/elements` rules (only if step 5 is done).

Acceptance (`v22-measure.mjs`, cloud box, 4x CPU, median of 5; baseline from `v22-r1.md`):

| Metric | Baseline | Target |
|---|---|---|
| `g o` | 428 ms | <= 200 |
| `g h` | 173 | <= 100 |
| `g f` first / second visit | 224 / 156 | <= 120 / <= 80 |
| Overview DOM nodes | 3547 | <= 1800 |
| Longest task in the first 3 s | 490-737 | <= 350 |
| First row, warm | 1139 | <= 900 |
| Requests in the first 5 s without input | now | now + 4 at most |

Tests: `web/src/view-prefetch-core.test.ts`, `list-cache.test.ts` (Today key), Rust
`overview_quad_shows_12_items` (next to `overview_quad_stacks_like_the_container_view`).

## WP-B: reply under the thread

Files: `web/src/islands/actions.ts` (`reply`), `web/src/sent.ts`, `web/src/islands/composer.ts`,
`server/src/web/templates.rs` (`thread_view` slot, `compose` class), `server/src/web/compose.rs`
(`inline=1`), new `web/src/reply-slot-core.ts`, `web/src/v22-b.css`, new `web/e2e/v22-b.mjs`.
No migration.

1. `thread_view`: empty `<div id="reply-slot">` as the last child of `.thread-body`.
2. `reply(mode)`: when a thread is open, `GET /compose?thread=..&mode=..&inline=1` into
   `#reply-slot` (swap `innerHTML`), then scroll the slot into view and focus the body. From the
   list (no open thread): open the thread first, then the same. Forward keeps the full pane.
3. `inline=1`: the same `form#compose` with class `inline`; no context card (the mail is above);
   the quote box, From, Cc / Bcc, files and the send menu stay. A button "Full editor" reloads it
   into `#pane` with the current text (draft slot carries it).
4. `sent.ts`: after a send with `after=stay` remove the form and keep the thread; `done` /
   `waiting` advance as now. `outbox-cancelled` puts the form back into the slot when that thread
   is still open, else into the pane as now.
5. Esc: first closes the inline form (draft kept), second closes the reader. Reply mode switch
   (`r` / `a`) reloads the slot.

Acceptance (`v22-b.mjs`, real keys):

- `r` on an open thread: the last message is still in the DOM and visible above the form;
  `document.activeElement` is the body textarea; at 4x within 150 ms (baseline 176).
- `r`, text, Ctrl+Enter with `after=stay`: the thread is still open, the slot is empty.
- `r`, text, Esc, `r`: the text is back ("Draft restored").
- `r` with `after=done`: next thread opens (v21 behaviour unchanged; `v21-a.mjs` still passes).
- Undo from the toast puts the form with its text back into the slot.
- Phone 390x844: the form fills the width; the send button is above the tab bar.

Tests: `web/src/reply-slot-core.test.ts` (where the form goes: slot / pane; Esc order), Rust
`server/tests/reply_inline.rs` (`inline=1` renders no context card, has `#compose.inline`; without
it the page is unchanged), existing `server/tests/after_send.rs` stays green.

## WP-C: drafts on the server, undo send with `z`

Files: `server/migrations/026_drafts.sql`, new `server/src/db/drafts.rs`, new
`server/src/web/draft_routes.rs` (+ route registration), `web/src/islands/drafts.ts`,
`web/src/draft-core.ts`, `web/src/islands/keys.ts` + `web/src/keymap.ts` (`z`, `f g` row),
`docs/workflow-api.md` ("Drafts"). Stretch: `server/migrations/027_vocab.sql`,
`server/src/db/search.rs`, `server/src/web/search_templates.rs`.

1. Migration 026: `drafts(key TEXT PRIMARY KEY, body TEXT NOT NULL, fields TEXT NOT NULL,
   updated_at INTEGER NOT NULL)`; `key` = `new`, `<thrid>`, `resend:<id>` (the localStorage keys
   without the prefix); `fields` = JSON (to, cc, bcc, subject, from, mode). Cap 256 KB per draft,
   200 rows (oldest dropped).
2. Routes: `GET /drafts/{key}` (404 when none), `PUT /drafts/{key}` (body + `updated_at`; an older
   `updated_at` than the stored one answers 409 with the stored draft), `DELETE /drafts/{key}`.
   CSRF and auth as every other route.
3. `drafts.ts`: localStorage stays the first write (unchanged, offline safe). Then a debounced
   `PUT` (2 s, and on `visibilitychange` hidden via `keepalive`). On open: local copy at once, then
   `GET`; a newer server copy replaces the text only when the user has not typed since the open
   ("Draft from another device · Use mine"). A successful `/send` and Discard send `DELETE`.
   `send` in `compose.rs` is not touched (the client deletes).
4. `z` right after a send (the undo toast is still up) calls the toast's cancel; else `z` is the
   list undo as now. `f g` gets its row in `keymap.ts`.
5. Stretch (only when 1-4 are green): migration 027 `CREATE VIRTUAL TABLE messages_vocab USING
   fts5vocab(messages_fts, 'row')`; when the ladder ends with 0 hits, look up terms of the same
   first letter and length +-1, edit distance <= 2 (Rust), highest `doc` count wins; show
   "Did you mean <term>?" as a link. Target: `invocie` offers `invoice`; a miss costs < 80 ms at
   60k threads (`bench_db`).

Acceptance:

- Two browser contexts (Playwright, `web/e2e/v22-c.mjs`): type a reply in A, wait 3 s, open the
  same reply in B: the text is there. Send in B: A's next open has no draft.
- Offline `PUT` failure: the text is still restored from localStorage after a reload.
- An older `PUT` gets 409 and does not overwrite.
- `z` within the toast time undoes the send (form back, outbox row cancelled); `z` later is the
  list undo.

Tests: `server/tests/drafts.rs` (round trip, 409, caps, auth, delete), `web/src/draft-core.test.ts`
(merge rule: newer server copy vs typed-since-open; debounce), `web/src/keymap.test.ts` (`z`
context, `f g`), stretch `server/tests/search_quality.rs` (`invocie`).

## Overlap and merge notes

- A: `main.ts`, list cache, overview. B: `actions.ts`, `sent.ts`, `templates.rs`, `compose.rs`.
  C: drafts, `keys.ts`, `keymap.ts`. Shared: `composer.ts` is B's; C must not edit it. `sent.ts`
  holds the undo toast: C calls an exported `undoLastSend()` that B's branch may move; resolve in
  the merge (B after C).
- Each WP adds its own CSS file and its own e2e script; none edits `app.css`.
- After the merge: run `v22-measure.mjs`, `v22-b.mjs`, `v22-c.mjs`, `v21-a.mjs`, `v21-measure.mjs`;
  put the result table at the end of `v22-r1.md` ("v22 result").

## Not in v22

Gmail Drafts sync, key remap and one key list for palette / `help.rs`, failed-send discard moving
the thread back, removing resent files, `forced-colors`, frame height cache, reader pool, lighter
rows. Reasons: `v22-r2.md`.
