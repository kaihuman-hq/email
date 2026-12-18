# Zero plan: reach inbox zero in about 2 minutes a day

Owner ask (2026-12-17): "I constantly have a full inbox and I hate it. The app must help me reach
inbox zero, with little of my time. If I delete mail often, ask me to make a rule. Be creative. Same
on mobile." Owner screenshot (desktop Overview): Screener 5, Needs answer 11-16, Waiting 4, Feed 30,
To do 11, Done 383. Needs answer holds notifications (GitHub CI failed, Bitpanda, MediaMarkt order
cancel / codes, Stripe); Feed holds stacks (printful, linkedin, substack, DEV digest, Trade Republic).

Study only. Next free migration: **043** (`server/migrations/042_size_labels.sql` is the last).

## 1. Why mail piles up in this app

1. **Screener "yes" = Needs answer for good.** `triage/rules.rs::decide`: an allowed sender gets
   `rule.target_container`, and `y` in the Screener uses `needs-answer`. Machine senders
   (Bitpanda, Stripe, MediaMarkt, GitHub) go through the same key as people, so every later
   notice lands in Needs answer, the one list the zero count watches.
2. **No idea of "notice" vs "message".** `workflow::is_automated` and `Facts::is_bulk` exist, but
   only stacks use them. A login code, a shipping update, a "CI failed" and a reply from a friend
   look the same in the list. Short-lived notices never expire.
3. **Superseded mail stays.** "CI failed" stays after a later "CI passed" for the same repo; "order
   shipped" stays after "delivered". Stacks group them, but the old ones are still open.
4. **Feed has no end.** Feed / Records are not in the zero count (`zero.rs::open_count`), but they show
   on the Overview and grow without a limit (30 here). Nothing archives unread Feed mail.
5. **Learning is slow and narrow.** v16 delete proposals need 4+ unopened deletes of one key and only
   propose *mail* (bottom of a list). "Move sticks" learns only from an explicit Move. Nobody learns
   from "I always press Done on this sender without opening it" and nobody proposes a *rule*.
   Rule from mail (`Shift L`) works, but the owner must think of it.
6. **No short daily routine.** The tools exist (bulk, stacks, proposals, Clear deck on mobile, zero
   game), but there is no one flow that says "these 6 batches, one key each, done".
7. **To do grows.** To do (11) has no ageing; old to-dos stay forever.

## 2. What others do (short)

- **HEY**: Screener with destination (Imbox / Feed / Paper Trail) at first contact; Feed and Paper
  Trail are not an inbox. Reply Later / Set Aside stacks.
- **Superhuman**: Split Inbox, Auto Labels (marketing, cold pitch, notifications auto-archived),
  "Get Me To Zero" (mark everything older than X as done, with undo), Auto Summarize.
- **SaneBox**: SaneLater (learned "not important"), SaneBlackHole (drag once = never again),
  daily digest of what was moved, SaneNoReplies.
- **Gmail / Spark / Clean Email**: Manage subscriptions (bulk unsubscribe by sender volume), Spark
  Gatekeeper + Smart Inbox (People / Notifications / Newsletters), Clean Email "Auto Clean" rules and
  "cleaning suggestions" (keep newest only, delete older than N days).

Gaps vs this app: auto-expiry by notice kind, "keep only newest", rules suggested from behaviour,
one daily batch flow, "archive the rest older than X". We already have Screener destinations,
stacks, proposals, delete rules, unsubscribe, the zero game.

## 3. Features, ranked by owner time saved

| # | Feature | Saves | Effort |
|---|---|---|---|
| F1 | Sweep: daily batch flow, one key per batch | high (the routine) | L |
| F2 | Rule suggestions learned from Done / Delete / Move | high (stops the inflow) | M |
| F3 | Notice kinds + expiry + "keep newest only" | high (CI, codes, orders) | M |
| F4 | Feed / Records auto-archive after N days unread | mid | S |
| F5 | Screener: suggest destination by kind (machine -> Feed / Records) | mid (fixes cause 1) | S |
| F6 | Stale To do batch + "rest older than N days" in Sweep | mid | S (inside F1) |
| F7 | Daily Sweep nudge (push at a chosen time) | low-mid | S |

Not now: AI summaries of batches (Nano too small, server AI optional), per-batch digest mail,
reading Gmail Trash history.

### F1 Sweep (daily, ~2 min)

A view that shows open mail as **batches**, best batch first, each with one suggested action and a
reason. One key acts on the whole batch, then the next batch has focus. Human mail is never batched
(only the stale To do batch shows people, and its default is Keep).

Batch sources, in this order (a thread is in at most one batch, the first that takes it):

1. `expired`: notices past their kind's life (F3), default **Delete**.
2. `superseded`: older threads of a stack with a newer "resolved" message (F3), default **Done**.
3. `proposed`: v16 delete proposals (reuse `proposals::*`), default **Delete**.
4. `notice:<key>`: automated mail in Needs answer grouped by stack key, else sender. Default **Move
   to Feed (sticks)** when the sender has never been answered, else **Done**.
5. `feed:<key>`: Feed / Records stacks and senders with 2+ threads, default **Done all**; with
   `List-Unsubscribe` and 0 opened in 30 days the default becomes **Unsubscribe + delete**.
6. `todo:stale`: To do older than 14 days, default **Keep** (alternatives Done, Snooze 1 week).
7. `rest`: Feed / Records unread older than 3 days, default **Done** ("Get me to zero").

Each batch: title (sender / stack name), count, unread count, up to 3 sample subjects, reason line
("5 of 5 unopened · last 2 weeks"), suggested action, alternatives, and "+ rule" toggle when F2 has a
suggestion for the key (on by default: acting also saves the rule). Header: "6 batches · 41 mails ·
about 2 min" (estimate 15 s per batch). End state: zero card + streak (zero game).

Desktop: view `GET /sweep` (sidebar under Needs you, palette "Sweep", chord `g q`, hash `#sweep`,
pref `start=sweep`). Keys (namespace `sweep`, in `keymap.json`): `Enter` / `e` = suggested action,
`#` delete, `d` done, `m` move to Feed, `u` unsubscribe + delete, `r` toggle "+ rule", `s` / `→` skip
(keep), `j` / `k` arrows move, `Space` expand the batch to its rows (normal row keys inside), `z` undo.
Toast per batch with Undo. Overview gets a "Sweep · 41" button in its head.

Mobile: screen `app/sweep.tsx` = deck of batch cards (reuse `DeckCard` look): swipe right = suggested
action, left = skip, tap = sheet with alternatives + "+ rule" switch + the rows. Entry: Today card
"Sweep · 6 batches · ~2 min" (above the Clear ring), More drawer Review group, deep link
`kmail://sweep`, push tap (F7). Undo bar like lists.

### F2 Rule suggestions (learned)

New `triage_log` (one row per Done / Delete / Move / To do done by me, with `opened` and `via`).
Deletes still also go to `delete_log` (proposals keep working). Keys as in proposals:
`stack:`, `from:`, `list:`, `domain:` (no free-mail domains).

Pure `zero::suggest::score(stats) -> Option<Suggestion>` over the last 60 days per key:

| Pattern | Bar | Suggestion text | Rule saved |
|---|---|---|---|
| deleted, mostly unopened | `del >= 3`, unopened >= 80 % | "You deleted 5 from Stripe, 4 unopened. Always delete?" | `delete` (alt: `delete_after` 7) |
| deleted after reading | `del >= 3`, median age at delete A | "Delete Bitpanda mail after 7 days?" | `delete_after` days = preset >= A (1, 7, 14, 30) |
| Done unopened | `done_unread >= 5`, >= 80 % | "Skip the inbox for DEV digest (straight to Done)?" | `archive` |
| Done after reading, from Needs answer, never answered | `done >= 5` | "Send MediaMarkt to Records?" | `move` records |
| moved to Feed twice by hand | `move_feed >= 2` | covered by Move sticks; no suggestion | - |

Guards (same as proposals): never for my own / answered senders, human senders only get "move", never
"delete"; Finance / Health / Gov / Personal need double counts; a Dismiss silences the key 30 days, the
second Dismiss for good. A key with an existing smart / sender rule is skipped.

When shown: (a) right after the action that crosses the bar: the action's toast gets a second line
"Always delete from Stripe? · Yes · 7 days · Not now" (desktop toast, mobile undo bar); at most 1 per
action, at most 3 per day; (b) on Sweep batches ("+ rule"); (c) list on `GET /suggestions` (Rules page
head, mobile Rules screen head). Accept = create the smart rule (existing `smart_rules` actions) and,
when `apply=1`, run it on matching mail already here (`POST /smart-rules/{id}/apply` path).

### F3 Notice kinds, expiry, keep newest

Pure classifier `workflow/notice.rs::kind(&Facts) -> Option<Kind>` (sender, subject, a few headers, no
body): `code` (login / verification / OTP / "your code"), `shipping` (shipped / out for delivery /
delivered / Versand / Zustellung), `order` (order confirmed / cancelled / Bestellung), `ci` (GitHub
Actions / CI / build / deploy, with `ok` / `fail` from the subject), `security` (new sign-in, password
changed), `receipt` (receipt / invoice / Rechnung / payment). Stored at ingest as `threads.notice_kind`
(latest message) and usable as smart-rule field `kind` (new `Field::Kind`, ops `is` / `is_not`).

New smart-rule action `keep_newest` ("keep only the newest of this stack open"): when a message
arrives for a stack key, older live threads of that key outside Done move to Done; for `ci` only when
the new one is `ok`. Plus expiry by `delete_after` (exists).

Defaults are **offered, not on**: the first Sweep shows a one-time "Notice rules" card with checkboxes
(all on, one key to accept): codes -> Done + delete after 1 day; shipping / order -> Records + keep
newest + delete after 30 days; ci -> keep newest (fail stays in Needs answer until a later ok); security
-> Records; receipt -> Records. Accept writes plain smart rules the owner can edit on `/smart-rules`.
Sweep's `expired` / `superseded` batches use the same rules for mail already here.

### F4 Feed / Records auto-archive

Prefs `feed_expire_days` and `records_expire_days` (0 = off; offered in the first Sweep at 7 / 30).
Daily job `timers::expire_feed` (with `delete_due`): unread, not flagged, not To do, not set aside,
not in a project, `last_message_at` older than N days -> Done (no delete), logged as `via = expire`.
Home "Rules at work" gets an "Auto-archived" line.

### F5 Screener destination by kind

`TriageDecision.suggest_feed` becomes `suggest: Option<Container>`: `records` for `receipt` / `order` /
`shipping` / `security`, `feed` for bulk / list mail, `done` for `code`, none for people. Desktop
Screener row shows the suggested destination as the primary button; `y` takes the suggestion when
there is one (`Shift Y` = Needs answer as before). Mobile Screener deck: right swipe = suggestion,
label on the card. Machine senders thus stop landing in Needs answer.

### F7 Daily nudge

Prefs `sweep_at` (local "HH:MM", default off) and `tzo` (sent by the client). `push::run_dispatcher`
sends once per day at that time, only when Sweep has >= 3 batches: Web Push + APNs "Sweep: 6 batches,
about 2 min" (tap -> `#sweep` / `kmail://sweep`). Mobile Settings + desktop Settings field.

## 4. Data (one migration, `043_zero.sql`, owned by WP-S)

```sql
CREATE TABLE triage_log (
  id INTEGER PRIMARY KEY, at INTEGER NOT NULL, gm_thrid INTEGER NOT NULL,
  from_addr TEXT NOT NULL, domain TEXT NOT NULL, group_key TEXT, list_id TEXT, kind TEXT,
  action TEXT NOT NULL,         -- done | delete | move:<container> | todo_done
  container TEXT NOT NULL, opened INTEGER NOT NULL, age_secs INTEGER NOT NULL,
  via TEXT NOT NULL             -- key | bulk | sweep | rule | expire | api
);
CREATE INDEX idx_triage_log_from ON triage_log(from_addr, at);
CREATE INDEX idx_triage_log_group ON triage_log(group_key, at);
CREATE INDEX idx_triage_log_list ON triage_log(list_id, at);
CREATE TABLE suggestion_verdict (key TEXT PRIMARY KEY, dismissals INTEGER NOT NULL, until INTEGER NOT NULL);
ALTER TABLE threads ADD COLUMN notice_kind TEXT;
CREATE INDEX idx_threads_notice ON threads(notice_kind) WHERE notice_kind IS NOT NULL;
```

Cap `triage_log` 365 days / 20000 rows (pruned hourly with `rule_runs`). Logging point: the one place
that moves a thread between containers (`thread_state::apply_container` and the trash schedule path),
with `via` passed by the caller. Backfill of `notice_kind`: background pass at start (marker
`app_kv notice_v1`), like `size_backfill`.

## 5. API (fixed shapes; D and M code against these)

Server module `server/src/zero/` (`sweep.rs` batches, `suggest.rs` scoring, `notice.rs` re-export);
DB `db/triage_log.rs`, `db/sweep.rs`.

`GET /api/v1/sweep?tzo=` (and Rust `zero::sweep::batches(conn, now, me) -> Sweep`):

```json
{"batches":[{"id":"notice:from:noreply@stripe.com","source":"notice","title":"Stripe",
  "count":5,"unread":4,"why":"5 of 5 unopened · last 14 days","ids":[101,102,103,104,105],
  "sample":[{"id":101,"subject":"Your receipt from …","at":1765900000}],
  "avatar":{"addr":"noreply@stripe.com","name":"Stripe"},
  "suggest":{"action":"move","to":"feed"},
  "alts":[{"action":"done"},{"action":"delete"},{"action":"delete_after","days":7}],
  "rule":{"key":"from:noreply@stripe.com","text":"Always send Stripe to Feed","action":{"type":"move","container":"feed"}}}],
 "setup":{"notice_rules":true,"feed_expire":true},
 "total":41,"est_seconds":90}
```

`action` in `done | delete | delete_after | move | unsub_delete | snooze | keep`.

`POST /api/v1/actions` new op (undo like every op):
`{"op":"sweep","batch":"<id>","ids":[..],"action":"done","days?":7,"to?":"feed","until?":<ts>,"rule":true}`
-> `{"ok":true,"done":[ids],"rule_id?":12,"undo":{...}}`. Server recomputes the batch and acts on
`ids ∩ batch` only (like `/proposals/trash`); `keep` records a skip for today (batch hidden until a new
thread joins). Undo restores containers / untrashes and deletes the saved rule.

`GET /api/v1/suggestions` -> `{"items":[{"key","text","evidence":{"n":5,"unopened":4,"days":14},
"actions":[{"id":"delete"},{"id":"delete_after","days":7},{"id":"archive"},{"id":"move","to":"records"}]}]}`.
`POST /api/v1/suggestions/accept` `{"key","action","days?","to?","apply":true}` -> `{"rule_id","applied":n}`;
`POST /api/v1/suggestions/dismiss` `{"key"}` -> `{"until"}`.
Every action result (`POST /actions` ops done / trash / move, desktop `POST /threads/{id}/container`,
trash, bulk) gains optional `suggest: {key,text,actions}` when that action crossed a bar (desktop HTML
routes: header `HX-Trigger: {"suggest": {...}}`).

`POST /api/v1/sweep/setup` `{"notice_rules":["code","shipping",...],"feed_expire_days":7,"records_expire_days":30}`
-> `{"rules":[ids]}`. Prefs keys `feed_expire_days`, `records_expire_days`, `sweep_at`, `tzo` in
`GET|PUT /api/v1/prefs` and desktop `/settings`.

Desktop (WP-D, HTML over the same Rust functions): `GET /sweep` page into `#list`, `POST /sweep/act`
(form: same fields as the op, JSON answer), `POST /sweep/setup`, `GET /suggestions` fragment,
`POST /suggestions/accept|dismiss`.

## 6. Work packages (parallel, separate branches from `claude/project-thread-622vad`)

Rule for overlap: WP-S owns `server/src/{zero,db,workflow,triage,imap,push}/**`, `server/migrations/**`,
`server/src/web/api/**`, `docs/workflow-api.md`. WP-D owns `server/src/web/{sweep,suggest}_*.rs`,
`server/src/web/{templates,routes,mod}.rs` one-block edits, `web/**`, demo seed for desktop. WP-M owns
`mobile/**`. Shared one-liners (`web/mod.rs` `.merge`, `db/mod.rs` migrations, `docs/agents/project.md`)
are merged by Q. WP-S pushes a **types-first commit** (`zero/` structs + `todo!()`-free stub returning an
empty `Sweep`, fixtures in `server/examples/demo/zero_sweep.rs`) within its first hour; D builds on
it, M uses its fixture back end (`mobile/src/api/fixture*`) and the JSON above.

### WP-S: server, data, API (model: **opus**)

- Migration 043, `db/triage_log.rs` (record, stats per key, prune), logging in `apply_container` /
  trash schedule with `via`.
- `workflow/notice.rs` classifier + `Field::Kind` + `Action::KeepNewest` in `workflow/smart.rs`;
  ingest sets `threads.notice_kind`; backfill pass.
- `zero/sweep.rs` (sources 1-7, one thread per batch, ordering), `zero/suggest.rs` (bars, guards,
  verdicts), F5 `triage::decide` suggestion, F4 `timers::expire_feed`, F7 dispatcher job.
- `/api/v1/sweep`, op `sweep`, `/suggestions*`, `/sweep/setup`, prefs, `suggest` on action results.
- Mock demo: `examples/demo/zero_sweep.rs` (threads 9900-9960: Stripe / Bitpanda / MediaMarkt notices
  in Needs answer, CI fail then ok, a code, Feed stacks, 3 stale to-dos; `triage_log` rows that put two
  suggestions over the bar).
- Tests first: `zero::suggest` unit (each bar, guards, sensitive double bar, dismiss twice),
  `notice::kind` table test (DE + EN subjects), `tests/sweep.rs` (batch order, one thread one batch,
  human mail never batched, op acts on intersection only, undo, rule saved + undo removes it),
  `tests/keep_newest.rs` (ci fail -> ok moves the fail), `tests/feed_expire.rs`, `tests/suggest_toast.rs`
  (5th Done-unread returns `suggest`). Docs: `workflow-api.md` "Inbox zero: Sweep and suggestions".
- Acceptance: all CI steps of `AGENTS.md`; `curl` list in the doc works on the mock demo.

### WP-D: desktop web (model: **opus**; sonnet for the CSS / screenshot pass)

- `server/src/web/sweep_routes.rs` + `sweep_templates.rs` (page, batch cards, setup card, end card),
  `suggest_templates.rs` (toast line, Rules page head list); sidebar entry, Overview head button,
  Screener primary button by suggestion (F5), Settings fields (F4 / F7).
- Browser: `web/src/sweep.ts` (chunk via `late.ts`), pure `sweep-core.ts` (focus after act, undo stack,
  estimate text), `suggest-toast.ts` (reads `HX-Trigger suggest`), `sweep.css` (brand tokens, card per
  batch, lime only on the suggested action), keymap rows namespace `sweep` + `g q`, palette entries.
- app.js budget: everything new is a chunk (budget 250 KB; check `v21-measure.mjs`).
- Tests: `server/tests/sweep_page.rs` (markup roles, keys data attrs), `sweep-core.test.ts`,
  `keymap.test.ts` passes. E2e `web/e2e/sweep.mjs` (fresh mock demo: 6 batches, Enter x6 -> zero card,
  `z` undo restores, "+ rule" creates a smart rule, suggestion toast after 5 Done on one sender,
  Screener `y` takes Feed for a machine sender). Screens `docs/design/zero/desktop-*.png` light + dark
  (sweep, batch open, setup card, toast, zero end).

### WP-M: mobile app (model: **sonnet**)

- `mobile/src/api/types-zero.ts` + `http-zero.ts` + `fixture-zero-core.ts` (+ `check-zero-core.ts`
  guard), `app/sweep.tsx` (deck of batch cards, swipe right = suggestion, left = skip, sheet for alts
  and "+ rule"), pure `src/sweep/sweep-core.ts` (order, undo, estimate), Today card, More drawer row,
  deep link `kmail://sweep`, suggestion line in the undo bar (`src/actions/`), Screener deck suggestion
  label (F5), Settings rows (feed expire, sweep time).
- Tests: `node --test` for the new cores; e2e step `mobile/e2e/steps-zero.mjs` in `flow.mjs`
  (fixture and server back end). Screens `docs/design/mobile/zero/` light + dark (Today card, deck,
  sheet, toast, done).

### WP-Q: merge, verify, screenshots (model: **opus**)

- Merge order S, D, M into `claude/project-thread-622vad`; resolve one-liners; `db::migrate` has 043.
- Run all CI steps, `node --test web/src/*.test.ts`, mobile cores, `web/e2e/sweep.mjs`, mobile
  `flow.mjs --only=zero` on a fresh mock demo (`DEMO_MOCK=1 DEMO_MOBILE_DIST=mobile/dist`).
- End-to-end check of the owner's case on the demo: Needs answer notices -> Sweep -> zero in <= 8 keys.
- Screenshots light + dark, desktop + mobile, copied to project files `zero/`; `docs/agents/project.md`
  note; PR body.

## 7. Risks

- Wrong auto-delete hurts more than a full inbox: delete suggestions need explicit accept; notice
  rules are offered, not on; people never get delete suggestions; every action has undo and Gmail
  Trash keeps 30 days.
- Classifier misses (German / mixed subjects): table tests with real-looking subjects; kind is only a
  hint plus rule field, never acts alone.
- Logging in `apply_container` touches a hot path: one insert in the same transaction; bench with
  `bench_db`.
- Parallel WPs on shared Rust files (`web/mod.rs`, `templates.rs`): kept to one block each, Q merges.
- app.js budget is near 250 KB: all new desktop code as chunks.
- `keep_newest` on stacks with mixed content (e.g. a GitHub stack of many repos) could archive the
  wrong thread: key on the full stack key (repo level), CI only.
