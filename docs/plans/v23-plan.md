# v23 plan: list paging and composer faults, server loose ends

Study `v23-r1.md`, evaluation `v23-r2.md`. Two work packages (WPs), each 50-60 min for one
implementer session, each on its own branch from `claude/v23-study`. Rules: test first, CI steps of
`AGENTS.md`, `node --test web/src/*.test.ts`, `pnpm build` in `web/`, a fresh mock demo per e2e
script (`DEMO_MOCK=1 cargo run --release -p email-server --example demo`, port 8097).
No migration in v23 (next free: 028).

Merge order: A, then B. A makes the client accept 204 for "no draft" (`drafts.ts:88` calls
`r.json()` on any ok answer); B then switches the server from 404 to 204. The WPs share no file.

## WP-A: list paging, composer, phone reply (browser)

Files: `web/src/more.ts`, new `web/src/more-core.ts` + test, `web/src/list.ts` (removal counter
only), `web/src/islands/drafts.ts`, `web/src/sent.ts`, `web/src/islands/composer.ts`,
`web/src/zero.ts`, `web/src/search.ts`, `web/src/islands/palette.tsx`, `web/src/keymap.ts` + test,
`web/src/v22-b.css`, `web/src/v21-d.css`, `web/src/attachments.css`, new `web/e2e/v23-a.mjs`.
Not: `islands/state.ts`, anything in `server/`.

1. C1: `more.ts` `htmx:configRequest` replaces an existing `limit` (strip it from `d.path`, set the
   parameter once). Pure `withLimit(path, n)` in `more-core.ts`.
2. C2: one request per tail. The `busy` mark must survive until the tail is replaced; drop a tail
   answer whose `offset` is below `ul.dataset.loaded`.
3. C3: count rows removed by own actions since the last full refresh (`list.ts::removeRows` adds,
   `restore` subtracts, a `#list` swap resets); `offset` sent = loaded - removed. Pure
   `nextOffset(loaded, removed)`.
4. C4: one `outbox-cancelled` listener per form with an `AbortController`, aborted when the form
   leaves the DOM (or one module-level listener that finds the live form).
5. C6 (client half): `drafts.ts` treats 204 and 404 as "no draft" (no `r.json()` on 204).
   C5: an explicit `a` / forward wins over the draft's saved mode; the draft's text is kept.
   R1: undo after send-and-Done uses `composer.ts::fullEditor` (context card present).
6. P1 + P2: phone: the body textarea is at least 5 lines high and in view above the Send bar, Bcc
   not covered, no lone "· then Done". Inline reply: body at least 6 rows, Send in view after `r`
   (`reply-slot-core.ts` scroll rule holds at 1280x800).
   P3: the phone bulk bar shows only with a selection. P4: `a.att` at least 44 px high on touch.
   P5: leaving search clears the box.
7. C8: run `v21-a.mjs` T5 ten times, find the cause (script wait or `cursor-core` race), fix that one.
8. R7: after a successful `/zero/tick`, refresh `.empty-facts`.
9. R8 (last; drop if out of time): palette commands take their `key` from `keymap.ts` by id;
   `keymap.test.ts` fails on a palette key that is not in the table. Fix the 4 wrong hints of r1.
   Stretch R10: palette actions and mark-read check `r.ok` and show the error toast.

Tests: `more-core.test.ts` (`withLimit`, `nextOffset`), `draft-core.test.ts` (mode rule),
`keymap.test.ts`. Acceptance `web/e2e/v23-a.mjs`:

- Done (264 rows): scroll to the end, `#` on 3 rows, wait 5 s, scroll: 0 requests with status >= 400,
  0 duplicate thread ids, unique ids = 261, each `offset` requested once.
- 20 composer opens + 20 inline replies: `outbox-cancelled` window listeners <= 2.
- Saved Reply draft, `a`: mode is Reply all, body text kept.
- 390x844: reply body top < 600 px and height >= 100 px; no control under 44 px in the thread;
  no bulk bar without a selection.
- 1280x800: after `r`, Send button bottom <= 800 and body height >= 110 px.
- `v21-a.mjs` T5 passes 10 of 10; `v22-b.mjs`, `v22-c.mjs`, `v21-d-phone.mjs` 0 fails.
- `v22-measure.mjs` all PASS on the plain demo; `app.js` < 280 KB.

## WP-B: server loose ends and the two slow views

Files: `server/src/web/draft_routes.rs`, `server/src/web/settings_routes.rs`, `server/src/web/zen.rs`,
`server/src/db/categories.rs`,
`server/src/web/resend_routes.rs`, `server/src/web/compose_extra.rs`, `server/src/web/compose.rs`
(extract the after-send undo helper only), `server/src/sender/worker.rs`,
`server/src/db/search_query.rs`, `server/src/db/thread_state.rs`, `server/src/imap/sync.rs`,
`server/src/web/category_routes.rs` + `category_templates.rs`, `web/src/islands/state.ts`, new
`web/e2e/v23-b.mjs`, `docs/workflow-api.md`. Not: other files in `web/src`.

1. C6 (server half): `GET /drafts/{key}` without a draft answers 204 (WP-A's client accepts it;
   do not edit `drafts.ts`).
2. C7: `/settings`: remove the inline handler; the behaviour goes into the page's script file.
3. S1: `/zen` renders 60 rows per container (was 200) with the existing `li.more` tail;
   `/categories` renders the first 100 senders per category group (or page) with a "more" tail.
   Then check C9 (`g c`, then `g k` opens the calendar).
4. R4: `resend_routes::refile` runs the APPEND retry right away (spawn the worker's retry function).
5. R3: `discard_failed` reads `after_send:<id>` and moves the thread back, with the same guard as
   `compose::cancel` (only while the thread is still where the send put it).
6. R5: `is:todo` in `search_query.rs`; undo of complete sends the earlier container
   (`state.ts` + `thread_state::set_todo` takes an optional `prev`). R2: `state.ts` undo paths `settle()`.
7. R6 (last; drop if out of time): `apply_flag_changes` sets / clears `pinned` from `\Flagged`,
   skipping threads with a queued flag row.

Tests: `tests/drafts.rs` (204), `tests/paging.rs` or new `tests/zen_page.rs` (60 + tail),
`tests/outbox_resend.rs` (refile retries at once; discard moves back; no move when the thread left),
`search_query` unit test (`is:todo`), `thread_state` test (undo keeps `todo_prev`),
`sync::tests::gmail_star_pins` + `..._skips_queued`. Acceptance `web/e2e/v23-b.mjs` (4x CPU):

- `g z` <= 500 ms, `g c` <= 500 ms (r1: 1512-1740 / 995-1602); `/categories` body < 8k chars of text.
- Open 5 threads and the composer: 0 console errors, 0 answers with status >= 400.
- `/settings`: 0 console errors; every control changes its pref.
- "Retry" on a not-filed row: row gone within 3 s (`DEMO_SEND_FAILED=1`).
- Search `is:todo` lists exactly the To do view's threads.
- `bench_db`: no line more than 10% slower than on the base.

## After both

Run every script in `web/e2e/` once on fresh demos, add a "v23 result" table to `v23-r1.md`, one
bullet per WP in `docs/agents/project.md`. Left for later, by decision: draft `rev`, keyset paging,
Gmail Drafts sync, key remap, `forced-colors`, removing resent files, new mail under an open reply form.
