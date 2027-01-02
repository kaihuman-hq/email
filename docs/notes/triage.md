# Triage

## Snooze, follow-up reminder, mute, set aside, send later, snippets, unsubscribe

- UX v4-c (productivity; chosen for value/complexity in a single-user keyboard-first client; API in `docs/workflow-api.md`, last two sections):
  1. Snooze (`h`; presets or typed `3h`, `2d`, `fri 9`, `2026-12-24`): thread goes to `done` + Gmail label `Snoozed`, wakes into its old container flagged "needs you"; new mail ends it.
  2. Follow-up reminder (`H`, or "remind" select in the reply form): back to Needs answer + flagged when nobody answered by then; local only.
  3. Mute (`M`): archive + Gmail label `Muted`; later mail on the thread is archived read.
  4. Set aside (`s`): pinned across containers (`/view/set-aside`), mirrored as Gmail star (`\Flagged`, visible in iOS Mail).
  5. Send later (compose "Send" menu, `Ctrl/⌘ Shift ↵`): a queued outbox row with a far `send_at`; `/outbox/scheduled` lists, cancels, sends now.
  6. Snippets (`;name` + Space/Tab in the composer, `{first}` / `{date}`; page `/snippets`).
  7. One-click unsubscribe (`Shift O`; `Shift U` is mark unread): RFC 8058 POST > mailto via outbox > link; then Done.
  Code: `db/thread_state.rs`, `web/state_*.rs`, `workflow/timers.rs` (30 s tick; snooze wake, reminders), `web/compose_extra*.rs`, `db/snippets.rs`, `unsubscribe.rs`; browser: `islands/state.ts`, `islands/compose-extra.ts`, `when.ts` (all times are computed in the browser, the server has no time zone). Migrations 007 (thread state) and 008 (snippets); v4-b has 006 (dev), v4-a 009-011 (sender index, trash).
  Skipped: thread notes, VIP senders, bundles digest (lower value here, or overlap with stacks / "needs you"). Gaps: a star set in Gmail does not pin locally; Snoozed / Set aside / Scheduled are reached through the palette (no sidebar entries; the `Snoozed` Gmail label does show under Labels); a reminder undo clears rather than restores an earlier one.

## Moving or deleting a whole stack

- UX v5-a: stack move/delete: stack head buttons Move (`m`) / Delete (`#`) call `POST /groups/move|trash|rule` (`web/stack_routes.rs`, client `moveStack`/`trashStack` in `islands/actions.ts`) for ALL threads of the stack; moving to needs-answer/feed/paper-trail upserts one smart rule per stack key (`db/smart_rules.rs::upsert_stack_rule`, no migration), delete makes no rule. Details and precedence: `docs/workflow-api.md`, "Stack move / delete".

## Stack keys: grouping npm scopes and machine senders

- UX v7-c: stack keys (`workflow/mod.rs`): npm scoped packages collapse to `npm:@scope`; `auto_template` stacks machine-sender mail by subject template (`tpl:<domain>:<template>`, kind `auto`, per message, so no "3 similar" threshold; human senders and bulk mail excluded). `smart_rules::migrate_stack_keys` (start) rewrites old `npm:@scope/pkg` stack rules. Details: `docs/workflow-api.md`, "Kinds and keys". Gap: subjects whose words (not numbers/paths) vary stay separate; no CSS touched.

## Double-check warning: lookalike senders and brand domains

- UX v8-b: "Double-check" (`web/templates/services.rs`) uses per-brand domain sets incl. country TLDs, `c.gle`, `googlemail.com`, `aws.com`/`amazonaws.com`/`awsapps.com`; lookalikes (`paypal-secure.xyz`, `paypal.de.evil.example`) still flagged. Auth-Results is not stored, so no DKIM/SPF shortcut.

## Sender categories (Finance, Shopping, Travel, ...)

- UX v14-b: sender categories (Finance, Shopping, Travel, Work & Dev, Social, Newsletters, Health, Gov & Utilities, Personal, Other; plan `docs/plans/v14-b-sender-categories.md`). Per sender address, `@domain` fallback; manual (migration 015 `sender_categories`) beats auto (`db/categories.rs`, pure heuristics on read, never at ingest). View `/categories` (sidebar, palette, `g c`, `#categories`; keys 1-9/0, Shift+digit = domain, `a` accept, `u` clear), row chip `.chip-cat` in `.meta` only (avatar/sender untouched), search `category:<id>|none`. API: `docs/workflow-api.md`, "Sender categories". Gaps: no on-device AI suggestion, not mirrored to Gmail, no list filter chip.

## To do: Gmail label, marking, completing

- UX v14-d: To do (plan `docs/plans/v14-d-todos.md`). Gmail label `To do` is the truth (`thread_state::TODO_LABEL`; migration 016 `todo_prev`); marking (`t`, palette, Move target `todo` = pseudo container on `POST /threads/{id}/container`, bulk bar icon) moves to Done + label; view `GET /view/todos` (sidebar under Needs you with unread/total count, `g t`, `#todos`) renders rows with `data-container="todo"`, so the fixed six row actions mean Done = complete, Waiting/Move = leave; `t` there puts back to `todo_prev`. Any explicit container move ends a to-do (`apply_container`); new foreign mail keeps it To do, back in Done, unread. API: `docs/workflow-api.md`, "To do". Gaps: a Gmail-set label does not move the thread out of its container; to-dos also show in Done (with the chip); undo of complete loses the original `todo_prev`; whole stacks cannot be moved to To do; no `is:todo` search operator (`label:"To do"` works).

## Moving a thread makes a sender rule; stale label echo from Gmail

- Move sticks: `move_routes::move_thread` to needs-answer/feed/paper-trail saves a rule implicitly (stack rule when the thread has `group_key`, else sender rule; `always=0` opts out; own-only / blocked senders just move, JSON `rule.kind`, `blocked`); client `moveTo` in `islands/actions.ts` undoes it (sender or stack). `imap/sync.rs::refresh` passes threads with a queued `SetLabels` as a skip set to `apply_flag_changes` so a stale `c/*` label echo cannot revert a local move. Tests: `tests/move_always.rs`, `sync::tests::moved_*`, `flag_changes_keep_container_*`.

## Inbox zero game: streak and recording

- v16 WP-A (inbox-zero game): `db/zero.rs`, `web/zero_routes.rs`, `web/src/zero.ts` / `zero-core.ts` / `zero.css`; API in `docs/workflow-api.md`, "Inbox zero game". Mock: `server/examples/demo/zero.rs` seeds 30 days, `DEMO_ZERO=1` starts at zero. Screenshots `docs/design/v16/`. Gap: needs an open tab to record; the facts chip loads before the day's tick (can show day n-1 while the line says day n).

## Delete proposals: which mails are suggested for deletion

- v16 WP-B (delete proposals; plan `docs/plans/v16-plan.md`, API `docs/workflow-api.md`, "Delete proposals"): pure rules `server/src/proposals/mod.rs`, storage `db/delete_log.rs` (migration 019: `delete_log`, `proposal_verdict`, `proposal_trash`), logged in `trash::commit` before purge (Trash only); `web/proposal_routes.rs` + `proposal_templates.rs`; `RowMeta.proposed` drives `data-proposed` / chip / Keep; `routes::container` splits rows and passes the section to `templates::thread_list_with`. Browser `web/src/proposals.ts` (+ `proposals-core.ts`, `proposals.css`). Mock threads 370-379 (`server/examples/demo/proposals.rs`). `db::migrate` now applies every missing version (018/019 can land in either order). Screens `docs/design/v16/`.

## Create a rule from an open mail

- Rule from mail: "Create rule from this email" (`Shift L`, palette entry on an open thread / cursor row / stack head, so also row More) loads `GET /smart-rules?thread=<id>` into `#pane`; the editor div carries `data-from-mail` (candidates from `workflow::smart::mail_candidates` over `smart_rules::mail_facts`: sender address (checked), domain regex, subject is / contains (one of), List-ID, own To address, stack). The lazy `rule-editor` chunk shows them as chips above the normal editor (pure `rule-mail-core.ts`), prefills Add label (existing via datalist or new) + Archive (Done), names the rule, and "Also apply to matching mail already here" runs `POST /smart-rules/{id}/apply` (Gmail mirror via `imap_queue`). Entry helper chunk `islands/rule-from-mail.ts`; copy buttons (`copy.ts`) became a click-loaded chunk to keep app.js under 250 KB. Fixes: only "Sender is" starts checked; `subject-has` is the subject template as a regex when tokens vary (`smart::subject_template`, `Subject matches “Build … passed for …”`); the label field starts empty (placeholder "Choose or type a label"; Create disabled while an Add / Remove label action has none, `rule-mail-core.ts::labelMissing`); the live count shows "Counting…" while a changed condition runs (a stale debounced count of the old conditions caused the wrong "3 match" for sender AND subject #1041; the server matcher was right); `ApplyResult.threads` lists every match and `tests/rule_from_mail.rs::preview_count_equals_apply_set` proves dry-run == apply (all / any, `#`, `/`, `%`, `_`, parens); after saving it opens the email again (`openThread`) with the toast "Rule created · applied to N conversations". E2e `web/e2e/rule-from-mail.mjs` (fresh mock demo; Build #1041 block = demo thread 313), screens `docs/design/rules/`.

## Rule operators in plain words, log of rule runs

- home-rules WP-A (easy rules + log; API `docs/workflow-api.md`, "Rule ops and rule_runs API"): plain ops `starts_with` / `ends_with` / `not_contains` / `is_empty` / `not_empty` in `workflow/smart.rs` (`Matcher::test` over all texts of a field); editor wording + "From domain" + one-sentence summary in `web/src/rule-text.ts` (regex under Advanced); every hit logged to `rule_runs` (`db/rule_runs.rs`, pruned hourly in `workflow/timers.rs`), page `GET /rules/runs` (`web/rule_runs_routes.rs`). Gap: day filter is a rolling window; no e2e screens.

## Rules that delete, or delete after some days

- Delete rules (API `docs/workflow-api.md`, "Delete rules and Delete in…"): smart-rule actions `delete` (trash flow, sweeper commits + `delete_log`) and `delete_after {days}` (Done + Gmail labels `To be deleted` + `Delete/YYYY-MM-DD`, UTC; labels are the only state, `workflow/delete_after.rs`); daily job `timers::delete_due` (start + once per UTC day) trashes due labels; "Delete in…" palette / bulk (`POST /threads/{id}/delete-after`, `/threads/delete-after`; `web/delete_after_routes.rs`, chunk `islands/delete-after.ts`, core `delete-after-core.ts`); row chip `.chip-delete` + `data-delete-on` on `.thread-row` / `article.thread`; AI rule format `delete` / `delete:<days>`.

## Which mail can be deleted without a click: only what a rule or "Delete in…" scheduled

- Audit 2026-12-30 (owner: nothing may be deleted unasked; his own delete rules and schedules are fine). Paths that trash mail: the owner's delete key / bulk / stack / Sweep / proposals (by hand), smart rules `delete` (on ingest and "apply to existing"), the daily job `timers::delete_due` (`Delete/<date>` labels from `delete_after` or "Delete in…"). Agents cannot trash or set schedule labels (`agent/ops_write.rs`, `is_app_label`); the API `label` op refuses them; Feed expiry and `keep_newest` only move to Done; a failed unsubscribe deletes nothing. Fix: the daily job trashes a thread only when every message carries the due `Delete/<date>` label, so a reply that came after the schedule is kept (thread kept, schedule labels dropped; `trash::claim` takes every message of the thread). Known edge: a `delete` rule trashes the whole thread, older messages included; a message arriving in the 10 s undo window of any delete goes with it.

## Inbox zero: Sweep batches, suggested rules, notice kinds, expiry

- Inbox zero (zero plan `docs/plans/zero-plan.md`, WPs S / D / M + Q; API `docs/workflow-api.md`, "Inbox zero"; migration 043; PR body `docs/pr-zero.md`): notice kinds (`workflow/notice.rs`, `threads.notice_kind`, rule field `kind`, action `keep_newest` = `db/notice.rs`, logged in `triage_log` via `rule`), `triage_log` (every Done / Delete / Move / To do with `via`) -> learned rule suggestions (`zero/suggest/**`, `suggest_routes::{trigger,trigger_many}`: HX-Trigger `suggest` on thread move, `/groups/move|trash`, `/view/{v}/bulk`; client `suggest-toast.ts`, `islands/actions.ts::suggestFrom`), Feed / Records expiry (`db/expire.rs`), Screener destination (`triage/dest.rs`), daily nudge (`push/sweep_nudge.rs`). Sweep `/sweep` (`g q`; `zero/sweep/{pure,build,run}.rs`, `web/sweep_{routes,templates}.rs`, chunk `sweep.ts`): batches expired / superseded (incl. the passed run itself) / proposed / notice / feed / todo:stale / rest; threads a Sweep act moved in the last 24 h are in no batch (`triage_log::swept`), the client drops acted batches a stale list refresh brings back (`acted`, 30 s); `unsub_delete` deletes nothing when the unsubscribe fails (`unsub_failed`). Counts: sidebar entry + Overview button (`web/sweep_count.rs`, cached per connection by fingerprint, ~1-8 ms); `#hints` shows Sweep keys (`sweep-core.ts::sweepHints`). Mobile: `mobile/src/sweep/**`, Today card, deck, sheet, undo-pill suggestion. Mock: `examples/demo/zero_sweep.rs` (9900-9941; 9941 crosses the Records bar on Done; Screener thread 2 = first card, suggested Feed). E2e `web/e2e/sweep.mjs [--shots=docs/design/zero]`, `mobile/e2e/flow.mjs --only=zero [--demo]`, shots `mobile/e2e/shots-zero.mjs --scheme=light|dark` (fresh demo each). Owner case: owner's notices = `g q` + 6 Enter (8 keys); on the demo 11 (proposals, GitHub acme/api, acme/web come first). Gaps: Home "Auto-archived" line, snooze not logged, nudge not run end to end, toast screen light only.

## Inbox zero round 2: machine mail skips Needs answer, deadline reminders, Feed and Records leave the Gmail inbox

- Inbox zero round 2 (2026-12-25; owner's mailbox showed 17 in the Gmail inbox, 9 by the app count): machine mail skips Needs answer (`triage/machine.rs`, wired after `decide` in `sync.rs::ingest` for new threads only), `is_automated` matches no-reply words inside a local part, notice kinds `account` / `review`, deadline reminders (`workflow/deadline.rs`, `sync.rs::deadline_reminder` after `on_new_message`, which clears reminders), Feed / Records leave the Gmail inbox (`Container::in_gmail_inbox`, one-time `db/inbox_out.rs`). API `docs/workflow-api.md`, "Inbox zero, round 2". Gaps: existing machine threads already in Needs answer are not moved (Sweep's notice batch takes them); the Sweep setup card is one-time, so an owner who answered it gets no `account` / `review` rules (add them under Rules); deadline dates are UTC days; weeklyfoo pitches and stale Waiting have no feature yet.

## Receipts and orders from info@ or invoice@ addresses go to Records, not Needs answer

2027-01-01: the owner asked why mail was "not archived anymore". Archiving itself worked (Feed and
Records were out of the Gmail inbox), but a Stripe receipt (`invoice+statements+acct_…@stripe.com`)
and order mails from `info@wir-machen-druck.de` sat in Needs answer, so in the Gmail inbox: those
addresses carry no no-reply marker, so `is_automated` and `notice::kind` missed them.
`notice::role_transactional` now gives a shipping / order / receipt kind to a role address
(`ROLE_LOCALS`: info, invoice, billing, orders, shop, …) when the subject is not a reply;
`sync.rs::machine_facts` treats that as machine mail, and `triage::machine::redirect` sends it to
Records. New threads only; nothing already filed moves. People's addresses and replies are untouched.

## Inbox zero round 3: strangers' notices, Bcc group mail, pitches, replies you owe

- Round 3 (2027-01-02; owner's Needs answer held 8 threads, about 1 a real reply). Signal: "never wrote to" = `db::contacts::wrote_to_addr` (`contacts.sent`, kept by the `messages` triggers; `Config::own_addresses` is the start-up set, so `stats::ensure` does not rebuild). In `sync.rs::machine_facts`, for new threads only: a stranger's notice (`notice::stranger_notice`: shipping / order / receipt / account, incl. terms of service, privacy policy, AGB, Datenschutz, Vertragsupdate; not replies) counts as machine mail and leaves Needs answer like round 2 (Records). `triage/machine.rs`: `bcc` (To + Cc has two or more addresses, none mine, `bcc_only`; one foreign address may be an alias) and `pitch` (`triage/pitch.rs::is_pitch`, phrases on subject + first 1500 body chars: "tools section", "future issue", "would this fit", "you link to", "partner enquiry", subject openers "one for the" ...), both only for non-automated, non-bulk strangers. Bcc: Needs answer -> Feed (a Bcc stranger in the Screener stays there). Pitch: Needs answer or Screener -> Feed, stack `pitch:all` "Pitches" (set after `classify_message` when no other stack). An own rule to Records / Done / Feed wins. Nothing deletes. Today: "Replies you owe" (`db/today.rs::owed_replies`) and quiet Waiting (14 days, `stale_waiting(.., quiet_days)`), notes `N days`; the Today note is now a `.meta` chip (`chip-due`), it used to cover chips. Tests: `sync::tests::round3_*`, `machine::tests`, `pitch::tests`, `notice::tests::stranger_*`, `tests/today.rs`. Gaps: existing threads are not re-sorted (Sweep's notice batch takes old receipts); the mobile Today card has no "Replies you owe"; pitch phrases are English only; a person who writes first with a pitch-like ask lands in Feed (not lost, but not screened).
