# v21 plan: flow edges, Today, search, phone, load, last sync gaps

Study `v21-r1.md`, evaluation `v21-r2.md`, design `v21-r3.md` (sections D1-D5 are binding).
Five work packages, one branch each (`claude/v21-wp-a` ... `-e`), merged by the parent into one PR.
Base: the merged v20 state (`66253e9` or later on `main`; start only after the v20 integration branch
`claude/eloquent-curie-njh0jh` has landed). Next free migration: 025 (023 / 024 are v20).

## Rules for every WP

- Test first (failing test, then code). Run the CI steps of `AGENTS.md` before the branch is done
  (`cargo test` when nextest / deny are not installed; say so). Web logic: `node --test web/src/*.test.ts`.
- Touch only the files listed under "Files". A needed change in another WP's file: write it in the
  hand-over note, do not make it.
- Hotspots and their one owner (others append a single line at the marked place, or the named
  function only):

  | File | Owner | Others |
  |---|---|---|
  | `web/src/islands/{keys,actions,palette}.ts(x)`, `web/src/{list,motion}.ts` | A | B: `GOTO` `h`, palette "Today"; D: one `ensureActions(row)` call in `motion.ts::rehover` |
  | `web/src/main.ts`, `web/vite.config.ts`, `web/public/{theme-init.js,_headers}` | D | A, B, C: one `init…()` line at the marked place |
  | `web/index.html` | D (head, shell, tab bar, template) | A: help dialog + hint bar block only |
  | `web/src/filters.ts` | C | B: `NAMED` `today` |
  | `server/src/web/templates.rs` | D (rows, `row_actions`) | B: `sidebar` fn only |
  | `server/src/web/routes.rs` | - | C: `search` only; E: `queue_imap` only |
  | `server/src/web/mod.rs` | - | route lines, append only; D: embedded-asset handler only |
  | `server/src/db/prefs.rs`, `web/settings_routes.rs` | A | B: value `today` for `start` |
  | `web/src/app.css` | nobody | new CSS in `web/src/v21-<wp>.css`, imported last |
  | `docs/agents/project.md`, `docs/workflow-api.md` | parent | each WP appends ONE bullet / ONE section at the end |
  | `Cargo.toml`, `Cargo.lock` | - | no new dependency is planned; ask the parent first |

- Screens: `DEMO_MOCK=1 cargo run -p email-server --example demo`, Playwright, `deviceScaleFactor: 2`,
  light + dark, saved to `docs/design/v21/<wp>-<name>.png`. Phone screens: `devices['iPhone 14']`.
- Demo data: each WP adds its own new file under `server/examples/demo/` plus one call line.
- Merge order: E, C, B, D, A (A last: its keymap table lists the keys of all others).

## Contracts between WPs

| Contract | Provider | User | Without the provider |
|---|---|---|---|
| `app_kv['backfill']` = `{"done":bool,"stored":n}` | E | B | absent = ready (today's behaviour) |
| `GET /today`, `#today`, `g h` | B | D (tab bar), A (keymap) | D links Overview; A lists the key anyway |
| `POST /send` field `after` | A | - | - |
| `window.__boot` promises (list, sidebar) | D | D | normal `hx-trigger` fallback |
| `ensureActions(row)` from `row-actions.ts` | D | A's `motion.ts` (D adds the call) | rows get actions on pointer-over only |
| exported `archive`, `snoozePicker`, `setCursor`, advance rule | A (exist today) | D (`touch.ts`) | signatures do not change |
| 503 on a failed queue insert | E | client retry / restore (v20) | - |
| keys `y` `b`, `g h`, `f g`, Ctrl/⌘ Shift D / W | A, B, C | A (`keymap.ts`) | table test fails on a missing key |

## WP-A: flow edges

Scope: D1. Screener keys, label picker, cursor rule, after-send, `c` focus, keymap table.

Files: `web/src/islands/{keys,actions,palette,composer}.ts(x)`, `web/src/{list,motion,sent,screener}.ts`;
new `web/src/{keymap,keymap.test,cursor-core,cursor-core.test,label-core,label-core.test}.ts`,
`web/src/help.ts` (renders dialog + hints), `web/src/v21-a.css`; `web/index.html` help dialog + hint bar
block; `server/src/web/compose.rs` (`send`: `after`), `server/src/db/prefs.rs`,
`server/src/web/settings_routes.rs` (`after_send`); new `server/tests/after_send.rs`;
new `web/e2e/v21-a.mjs`.

Tests first:
- `web/e2e/v21-a.mjs` step 0: reproduce R1 T3 (no selected row after `e` on a fresh list and after a
  stack removal) and T5 (8 deletes in a 262-row Done list leave 0 rows); both must fail before the fix.
- `cursor-core`: next visible row, else previous, else none; across stack borders; restored row on undo.
- `label-core`: order exact > prefix > substring > create; create first only with no match.
- `keymap.test`: no duplicate key per `when`; every `GOTO` entry and every `case` label of `keys.ts`,
  `fold.ts`, `filters.ts`, `more.ts`, `zen.ts` is in the table.
- `after_send.rs`: `after=done` moves the thread and queues the label row in one transaction; undo
  (`/outbox/{id}/cancel`) restores the container; a new mail ignores `after`; bad value = 400.

Acceptance (mock demo, numbers in the PR):
- Screener: 4 senders decided with 4 keys (`y` / `b`), no mouse; `e` there moves nothing.
- `l` Fin Enter applies "Finance" (3 keys + text), no label "Fin" exists afterwards.
- 30 mixed removals (Done, delete, stack Done, move): a selected row after every one; `z` lands on
  the restored row.
- `r`, text, Ctrl+Enter: the next thread is open, the answered one is in Done; Undo brings both back.
- `?` lists `g x`, `g c`, `y`, `Shift D`, `u`, `i`; `J K` once per context.
- Screens: `a-screener-keys.png`, `a-label-picker.png`, `a-help.png`, `a-after-send.png`.

## WP-B: Today and first run · migration 026 only if needed

Scope: D2.

Files: new `server/src/web/today.rs`, `server/src/db/today.rs` (+ `mod` / route lines);
`server/src/web/{empty,help}.rs`; `server/src/web/templates.rs` ONLY `sidebar` (Today entry);
`server/src/web/zero_routes.rs` ONLY the tick guard while syncing; new `web/src/{today,today-core,
today-core.test}.ts`, `web/src/v21-b.css`; single lines: `GOTO` `h`, palette entry, `NAMED` `today`,
pref value; demo: new `server/examples/demo/{today,empty}.rs` (`DEMO_EMPTY=1|syncing`; a reminder and
a snooze due today, three stale Waiting threads); new `server/tests/{today,first_run}.rs`.

Tests first:
- `due_between` returns reminders and snoozes inside the local day only (two `tzo` values around
  midnight); `stale_waiting` = Waiting, newest message mine, older than 3 days, oldest first.
  `EXPLAIN QUERY PLAN`: no `SCAN threads` (else migration 026 adds the index).
- `/today`: sections in the D2 order, empty ones absent, cap 20 with "All N", rows are ordinary
  options (`role=option`, unique ids across sections); without a calendar no Agenda section.
- First run: with `backfill.done = false` the default list and `/empty/facts` contain no "Inbox zero"
  and no "caught up", and show the stored count; `/zero/tick` records nothing; key absent = as today.
- `today-core`: section focus order for `[` `]`; `filters.test.ts`: `#today` opens the view.

Acceptance:
- `g h` shows the day in one request, under 100 ms at 4x CPU on the mock; `e` / `t` / `h` act on rows
  there; SSE refresh keeps the cursor.
- `DEMO_EMPTY=syncing`: "Getting your mail · 1,240 messages so far" + the container guide.
- Screens: `b-today.png`, `b-today-empty.png`, `b-first-run.png`, `b-syncing.png` (light + dark),
  `b-today-phone.png`.

## WP-C: search

Scope: D3.

Files: `server/src/db/{search,search_query}.rs`; `server/src/web/search_templates.rs`;
`server/src/web/routes.rs` ONLY `search`; new `server/src/web/search_extra.rs` (recent, Gmail search;
+ route lines); `web/src/{search,filters}.ts`, `web/src/search.css`; new `web/src/{search-core,
search-core.test}.ts`; `server/examples/bench_db.rs` (rows for `best`, ladder); new
`server/tests/search_quality.rs`; demo: new `server/examples/demo/search.rs` (mails for the cases below).

Tests first (`search_quality.rs`, on a fixed set of 30 mails):
- `best`: a subject hit ranks above a body-only hit of the same age; a sender-name hit above a body
  hit; of two equal hits the newer wins; operator-only queries are newest first; `sort:newest` wins.
- Variants: `Mueller` finds `Müller`, `Strasse` finds `Straße`, and the reverse.
- Ladder: `launch review` (words in two messages of one thread) is found at step 2; `invo rech` at
  step 3; `invoice zzz` at step 4; the fragment names the step; an exact hit never shows the notice.
- `a OR b`, `from:x OR from:y`; a lone `OR` is text. Property test: no input panics or yields
  invalid FTS syntax (reuse the existing special-character cases).
- Excerpt has `<mark>` around hits and stays escaped (`<script>` in a body).
- Recent: 8 distinct, newest first, needs a session, CSRF on POST.
- Gmail search against the fake IMAP server: UIDs map to local threads; unknown UIDs are counted.

Acceptance:
- `bench_db`: text search with `best` under 25 ms at 60k threads (now 17 ms for `sort:relevance`);
  a 4-step ladder miss under 60 ms.
- R1 section 5 table re-run: `Depotuebersicht` 1 hit, `launch review` found, `invocie` still 0 (stated).
- `/` twice selects the text; Enter puts the cursor on row 1.
- Screens: `c-best.png`, `c-looser.png`, `c-recent.png`, `c-gmail.png` (light + dark).

## WP-D: phone and load

Scope: D4.

Files (owner of `main.ts`, `vite.config.ts`, `index.html` shell, `templates.rs` rows):
`web/src/main.ts`, `web/vite.config.ts`, `web/index.html` (head, shell, `<template id="row-actions">`),
`web/public/{theme-init.js,_headers}`; new `web/src/{touch,swipe-core,swipe-core.test,row-actions,
boot-core,boot-core.test}.ts`, `web/src/v21-d.css`; one call line in `web/src/motion.ts`;
`server/src/web/templates.rs` (`row_actions`, row functions, their tests); `server/src/web/mod.rs`
ONLY the embedded-asset handler (`/assets/c/*` immutable); `server/tests/{headers,web}.rs` cases for
both; new `web/e2e/{v21-measure,v21-d-phone}.mjs`.

Tests first:
- `swipe-core`: thresholds (35% or flick), vertical scroll wins, cancel springs back, no action on
  Screener rows / stack heads.
- `boot-core`: start URL from hash / `pref:start`; fallback when the promise rejects.
- Server: list rows contain no `.row-actions` except invite rows; a 100-row page is under 150 KB;
  `/assets/c/x-<hash>.js` is `immutable`, `/assets/app.js` stays `no-cache`.
- `v21-d-phone.mjs` (iPhone 14): tap on the FAB opens compose; no input under 16px on compose,
  search, settings; no visible control under 44px on list, thread, Screener; More sheet reaches
  Today, To do, Calendar, Settings, a label; swipe right on a row = Done + undo toast.

Acceptance (`v21-measure.mjs`, next to the R1 numbers):
- First row painted, cold, 4x CPU: under 450 ms (570); the list request starts before `app.js` ends.
- Entry `app.js` under 270 KB raw (341); first load fetches no calendar chunk; `g k` loads it once
  and the calendar works (run `web/e2e/calendar.mjs`).
- List HTML under 1.5 KB per row (2.9); `g o` at 4x under 180 ms (238); hover actions, `rehover`
  (3 clicks at one spot delete 3 rows) and invite overlays behave as before.
- The v20 smoke asserts all run and pass.
- Screens: `d-phone-list.png`, `d-phone-more.png`, `d-phone-swipe.png`, `d-phone-compose.png`,
  `d-tablet-list.png` (light + dark), `d-hover-actions.png`.

## WP-E: last sync gaps · migration 025

Scope: D5.

Files: `server/migrations/025_outbox_append.sql`; `server/src/imap/{sync,client,mod}.rs`;
`server/src/db/{imap_queue,outbox,outbox_attachments}.rs`; `server/src/sender/worker.rs`;
`server/src/web/routes.rs` ONLY `queue_imap`; `server/src/web/workflow_routes.rs` ONLY `queue_ops`;
`server/src/web/compose_extra.rs` + `compose_extra_templates.rs` ONLY the failed rows of
`/outbox/scheduled`; new `server/src/web/resend_routes.rs` (+ route lines); `server/tests/imap_queue.rs`,
`server/tests/imap_queue/fake.rs`; new `server/tests/{imap_timeout,outbox_resend}.rs`; demo: new
`server/examples/demo/failed.rs` (one failed send with a file, one "not filed" row).

Tests first:
- Fake server goes silent after the STORE command (no FIN): the worker reconnects within the command
  timeout (test `Timing` = 200 ms), the queue row is still there and is applied after the reconnect;
  same for a silent login and a silent FETCH.
- Flags supersede: parked `\Seen` row + newer accepted `\Seen` row over a superset of UIDs = parked
  row gone; different flag or wider UID set = kept.
- Queue insert failure (closed DB handle in the test): the POST answers 503 and the thread keeps its
  old container; nothing is sent over the channel.
- APPEND: backoff schedule; after 12 failures the row is listed as "Sent, but not filed"; Retry files
  it; the mail is never re-sent (provider mock call count stays 1).
- Failed send: attachments still on disk / in the table; "Edit and resend" opens compose with the
  same fields and files; queuing removes the failed row; Discard deletes the files.
- `app_kv['backfill']` is written at start, per chunk, at the end.

Acceptance:
- Fake server frozen (`kill -STOP`) mid-command, then a fresh fake server started on the same port:
  the worker reconnects and new mail flows within 90 s (log lines in the PR).
- Mock demo: Scheduled pane shows both failed kinds; screens `e-send-failed.png`, `e-not-filed.png`,
  `e-resend.png` (light + dark).

## After the merge (parent)

- Run `web/e2e/v21-measure.mjs`, `web/e2e/v21-a.mjs`, `web/e2e/v21-d-phone.mjs` and `bench_db`; add a
  "v21 result" table to `v21-r1.md` (triage keys per verb, first row at 4x, row size, search cases).
- `docs/agents/project.md`: keep the five WP bullets; deferred list for v22: reply box under the thread
  (with a composer rewrite), Gmail Drafts sync, typo tolerance, compound-word search, palette and
  `help.rs` from `keymap.ts`, remap, long-press menu, `forced-colors`, unused elements CSS.
