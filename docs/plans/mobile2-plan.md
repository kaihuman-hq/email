# Mobile v2: implementation plan

Round 3 of 3. Base: `mobile2-r1.md` (study), `mobile2-r2.md` (decisions, kept unless section 1 changes them).
No code yet. Contract for the work-package sessions: file ownership and JSON shapes are fixed here.
`M/` = `mobile/`, `W/` = `server/src/web/`, `S/` = `server/src/`. v1 conventions (`mobile-plan.md` sections 2, 3) stay:
exact pins, snake_case, ids = decimal strings, unix seconds, absent = omitted, errors `{"error":{"code","message"}}`.

## 1. Last pass on R2 (checked against the code)

| R2 open item | Found | Consequence |
|---|---|---|
| `/security` script entry | Page loads `/theme-init.js` + `auth_templates::auth_script()` = `assets/auth.js` (own vite entry `web/src/auth.ts`, `vite.config` `authEntry`; one delegated click listener on `[data-auth]`). `copy.ts` is a click-loaded chunk of `app.js`, not on this page. CSP `script-src 'self'`. | Countdown + copy go into `web/src/auth.ts` (pure part `auth-core.ts::{remaining, mmss}`); no new entry, `app.js` budget untouched. `[data-copy]` gets its own 6-line handler there. `a[href^=kmail:]` is a plain link (CSP has no `navigate-to`). |
| Notify scope storage | `app_kv['notify_scope']` (`notify_routes::SCOPE_KEY`, pub), read `notify_routes::scope(c)` (pub), write `store::kv_set(c, SCOPE_KEY, v)` inside private `set_settings`; values `important` / `all`. | `DevicePut.scope` calls `kv_set` with the same check; `GET /config` returns `notify_scope`. No edit of `notify_routes.rs`. |
| Rules preview / dry-run | `workflow_routes::rule_dry_run` (`POST /smart-rules/dry-run`): placeholder `Action::MarkRead` when actions are empty, `smart::compile(0, ..)`, then private `run_rule(s, compiled, dry_run) -> ApplyResult {dry_run, matched, changed, threads, sample}` (wraps `smart_rules::apply_to_existing`, sends `Wake` + `notify` when not dry). `rule_apply` uses the same fn. | WP-0 makes `run_rule`, `ApplyResult`, `rule_err` `pub(crate)` (keywords only). `/rules/preview` = compile + `run_rule(.., true)`; `/rules/{id}/apply` = `run_rule(.., false)`. `n` = `matched`, `threads` = first 50. |
| Rule `summary` | `web/src/rule-text.ts` is 87 pure lines (`describeCond`, `describeAct`, `sentence`). | Client core: WP-M4 ports it to `M/src/rules/rule-text-core.ts` (the editor needs the live sentence anyway). The server sends no `summary`. |
| Crate | `qrcodegen` 1.8.0, MIT, zero deps; `Cargo.lock` has no QR crate. | Workspace pin `qrcodegen = "=1.8.0"`; `server/Cargo.toml` uses it. |
| Migrations | `042_size_labels.sql` is the last. No WP below adds a table or column. | None. 043 stays free. |
| Handler locations | `compose_extra.rs` holds `send-now`, failed discard and unsubscribe; `ai_routes.rs` holds rsvp + agenda; `state_routes.rs` mute / remind (handlers private, logic inline); `resend_routes.rs` resend / refile; `sync_routes.rs` one `POST /sync/problems`. | Unsubscribe moves to WP-S4 (owner of `compose_extra.rs`); core fns are split out by the owning WP (table in section 2). |
| Test glob | `ci-extra.sh`: `node --test mobile/src/*-core.test.ts mobile/src/*/*-core.test.ts` (one level). | New cores sit at `M/src/<dir>/<name>-core.ts`, never deeper. |
| Document picker | `expo-document-picker` is not in `M/package.json`. | WP-M3 pins the SDK 58 version if it is >= 24 h old on the day (`pnpm` `minimumReleaseAge`); else Files stays out and the plan gap is noted. |

## 2. Work packages and ownership

WP-0 runs first and alone and is merged before the others start. Then four sessions in parallel; WP-Q2 after their merge.

| WP | Area | Model | Depends on |
|---|---|---|---|
| WP-0 | bug fixes B1-B6, QR pairing end to end, seams for the others | opus | - |
| WP-S3 | server: new ops, list views, thread doc, send fields, rsvp, agenda, config | opus | WP-0 |
| WP-S4 | server: rules, projects, activity, outbox, unsubscribe, prefs, signatures, senders, sync problems | sonnet | WP-0 |
| WP-M3 | mobile: thread actions + sheets, attachments, invite card, compose additions, multi-select | opus | WP-0 (fixture back end; server not needed) |
| WP-M4 | mobile: screens Activity, Projects, Labels, Rules, Outbox, Calendar, Spam / Trash, Settings | sonnet | WP-0 (fixture back end) |
| WP-Q2 | fixtures from the mock demo, `flow.mjs`, screenshots | sonnet | all |

Seams WP-0 creates (so no later WP edits a shared file):

| Shared file | Seam | Later owner / how others add |
|---|---|---|
| `W/api/mod.rs` | `private_routes()` gains `.merge(triage::routes()).merge(manage::routes())`; stubs `W/api/triage/mod.rs`, `W/api/manage/mod.rs` return `Router::new()` | S3 owns `triage/**`, S4 owns `manage/**`; nobody edits `mod.rs` again |
| `W/api/model.rs` | - | S3 only (changed v1 shapes, `Op`). S4 shapes live in `W/api/manage/model.rs` |
| `W/workflow_routes.rs` | `run_rule`, `ApplyResult`, `rule_err` -> `pub(crate)` | S3 only afterwards (spam / label / needs cores) |
| `server/tests/common/mod.rs` | `api_guard(app, &[(method, path)])`: each path answers 401 without a token and 401 with only a session cookie | S3 / S4 call it from their own test files; `api_auth.rs` untouched |
| `M/src/api/types.ts` | split: `types.ts` (v1 shapes; `Api = ApiCore & ApiTriage & ApiManage`; re-exports), `types-triage.ts`, `types-manage.ts`. WP-0 writes into them the type-only text of section 3 (new `Op` variants, changed shapes) and empty `ApiTriage` / `ApiManage` | M3 owns `types-triage.ts`, M4 `types-manage.ts` |
| `M/src/api/{http,fixture}.ts`, `fixture-core.ts`, `check-core.ts` | each spreads `...triage(ctx)`, `...manage(ctx)` from stubs `http-triage.ts`, `http-manage.ts`, `fixture-triage-core.ts`, `fixture-manage-core.ts`; unknown op in the fixture = `{ok:false,error:"unknown_op"}` | M3 / M4 fill their stub; new shape checks in `check-triage-core.ts` / `check-manage-core.ts` |
| `M/src/ui/Dock.tsx`, `M/src/sheets/More.tsx` | Dock: `⋯` button + Demo chip `Pressable`. More sheet renders `M/src/nav/more-core.ts::MORE_ROWS` (`{key,label,icon,route,ready,badge?}`); WP-0 ships all nine rows, only Settings `ready` | M4 owns `more-core.ts` (flips `ready`, badge = failed sends). Dock.tsx frozen |
| `M/app/_layout.tsx` | `PillHost` only in `Overlays`; `onboarding/*`, `connect` declared | M4 adds its `Stack.Screen` lines; M3 adds none (sheet hosts mount in `M/src/actions/Overlays.tsx`, M3 owns it) |
| `M/fixtures/` | - | M3 / M4 add new files only (`thread-invite.json`, `rules.json`, ...); Q2 regenerates all |
| `M/e2e/flow.mjs` | WP-0 adds the bug checks | M3 / M4 write `M/e2e/m3.mjs`, `m4.mjs` (import `lib.mjs`); Q2 folds them into `flow.mjs` |

Other single-owner files: S3: `W/api/{actions,list,thread,send,device,search}.rs`, `W/{state_routes,delete_after_routes,stack_routes,ai_routes,compose}.rs`.
S4: `W/{home,project_routes,rules_routes,category_routes,signature_routes,settings_routes,sync_routes,resend_routes,compose_extra}.rs`.
M3: `M/app/thread/[id].tsx`, `M/app/compose.tsx`, `M/app/search.tsx` (after WP-0), `M/src/clear/Letters.tsx`, `M/src/ui/{MailList,Row,acts}.ts(x)`, `M/src/sheets/**` except `More.tsx`.
M4: `M/app/{list,today,settings}.tsx` (after WP-0), every new `M/app/*.tsx`, `M/src/data/{queries,prefs}.ts(x)`. M3 needs a query: it adds `M/src/data/queries-triage.ts`.
Web handlers keep their form parsing and markup; the owning WP splits `pub(crate) async fn <name>_core(s, args) -> AppResult<T>` out of each handler it reuses (as v1 did).

## 3. API additions (fixed; `api` stays 1, all additive)

Types WP-0 copies into `types-triage.ts` (S3 mirrors them in `model.rs`):

```ts
type Op2 =
  | { op: 'mute'|'needs'; ids: Id[]; on: boolean }
  | { op: 'remind'; ids: Id[]; at: number }                       // 0 clears
  | { op: 'label'|'project'; ids: Id[]; add: string[]; remove: string[] }
  | { op: 'delete_after'; ids: Id[]; days: number; restore?: string }  // days 0 cancels; restore "YYYY-MM-DD" (undo only)
  | { op: 'spam'|'not_spam'; ids: Id[] }
  | { op: 'stack_move'; key: string; from: Container; to: Container; always?: boolean };
type View2 = View | 'spam'|'trash'|'needs-you'|'label'|'project';  // label: ?l=<label>, project: ?p=<name>; flat, keyset
interface State2    { remind_at?: number; delete_on?: string }      // merged into State
interface Thread2   { projects?: string[] }                         // merged into Thread; omitted when empty
interface Invite    { title: string; start: number; end: number; all_day: boolean; where?: string;
                      answer?: 'yes'|'maybe'|'no'; cancelled: boolean; can_answer: boolean }
interface ThreadDoc2 { unsub: boolean; invite?: Invite }            // merged into ThreadDoc
interface SendIn2   { mode?: 'new'|'reply'|'reply_all'|'forward'; send_at?: number; after?: 'stay'|'done'|'waiting';
                      project?: string; resend_of?: string }        // SendOut + send_at?
interface DevicePut2 { scope?: 'important'|'all' }
interface Config { kaihuman_url?: string; calendar: boolean; notify_scope: 'important'|'all';
                   categories: { id: string; label: string }[]; delete_after_days: number[];
                   labels: { name: string; hue: number; n: number; unread: number }[] }
interface AgendaItem2 { id: string; start: number; end: number; all_day: boolean; title: string; where?: string; answer?: string }
```

| WP | Method path | Request | Response | Reuses |
|---|---|---|---|---|
| S3 | `POST /actions` + `Op2` | as above | `OpResult` with `undo` (table below) | see below |
| S3 | `GET /list/{view}` + `View2` | `?l=` / `?p=`, `after`, `n` | `ListPage` (no stacks) | `list_spam`, `db/trash.rs`, `needs_action_threads_after`, `label_threads_after`, project rows of `project_routes` |
| S3 | `GET /threads/{id}` | - | `+ unsub`, `invite`, `state.remind_at`, `state.delete_on`, `thread.projects` | `unsubscribe::for_thread`, `message_ics` / `invite_chip`, `delete_after` labels |
| S3 | `POST /send` | `SendIn` + `SendIn2` | `SendOut` (+ `send_at`) | `sender/quote.rs` forward, `plan_send_at`, `compose::move_in_txn`, `projects::add_pending`, `outbox::take_for_resend` |
| S3 | `PUT /device` | `+ scope` | 204 | `store::kv_set(SCOPE_KEY)` |
| S3 | `GET /search?gmail=1` | - | unchanged | `SearchRaw` path of `routes::search` |
| S3 | `GET /config` | - | `Config` | `list_labels` minus `is_app_label`, `categories`, `[kaihuman] app_url`, `cal_account` |
| S3 | `POST /threads/{id}/rsvp` | `{"answer":"yes"\|"maybe"\|"no"}` | `{"answer":"yes","via":"calendar"\|"mail"}` | `ai_routes::thread_rsvp` core |
| S3 | `GET /agenda?tzo=&days=14` | - | `{"connected":true,"items":[AgendaItem2]}` (`days` 1..31) | `ai_routes::agenda` core, `store::events` |
| S4 | `GET /activity?tzo=&range=24h\|7d\|4w` | - | `{"heat":{"first_day","days":[n],"levels":[0..4]},"report":{"yesterday":R,"week":R},"arrivals":[[t,n]],"rules":[{"rule_id","name","total","last_at","actions":[s],"runs":[{"at","thread","from","subject","actions":[s]}]}]}`; `R={received,sent,rules,archived,deleted,spam,senders,busiest?:{hour,n},top:[{addr,name,n}],others?:{n,senders},compare?:s}` | `home::load` -> `Data`, `home::{levels,compare,others}` |
| S4 | `GET /projects` · `POST /projects` `{"name"}` · `POST /projects/rename` `{"from","to"}` | | `{"items":[P]}` · `{"project":P}`; 409 `conflict`; `P={name,threads,unread_threads,last_at?,contacts,hue,editable}` | `projects::{list,create,rename}` (no merge) |
| S4 | `GET /projects/contacts?p=` | - | `{"items":[{"addr","name","sent","recv","last_at","mine"}]}` | `projects::contacts` |
| S4 | `GET /rules` | - | `{"smart":[Rule],"sender_total":n}`; `Rule={"id","name","enabled","position","conditions":{"match":"all"\|"any","conditions":[{"field","op","value","header"?,"negate"?}]},"actions":[{"type":"add_label","label":"X"}]}` (serde of the stored `Conditions` / `Action`) | `smart_rules::list` |
| S4 | `POST /rules` · `PUT /rules/{id}` | `{"name","enabled","conditions","actions"}` | `Rule`; 400 `bad_rule` + validator text | `smart::validate`, `smart_rules::{create,update}` |
| S4 | `DELETE /rules/{id}` · `POST /rules/{id}/state` `{"enabled"?,"position"?}` | | 204 · `Rule` | `smart_rules::{delete,set_enabled,move_to}` |
| S4 | `POST /rules/preview` `{"conditions"}` · `POST /rules/{id}/apply` | | `{"n":14,"threads":["1",..]}` (<= 50 ids) | `workflow_routes::run_rule` |
| S4 | `GET /rules/from-thread/{id}` | - | `{"facts":{"from_addr","from_name","subject","list_id"?,"to_own"?,"group_key"?,"group_title"?},"candidates":[{"id","label","group"?,"checked","condition":{..}}],"name"}` | `smart_rules::mail_facts`, `smart::mail_candidates` |
| S4 | `GET /sender-rules?q=&after=` | - | `{"items":[{"addr","decision":"allow"\|"block","target"?,"n"}],"next"}` (change = v1 op `screen`) | `db/rules.rs`, `sender_stats` |
| S4 | `PUT /senders/category` | `{"addr","category":"finance"\|null,"domain"?:true}` | `{"category"?,"source":"manual"\|"auto"\|"none"}` | `db/categories.rs` |
| S4 | `GET /outbox` | - | `{"scheduled":[{"id","to":[s],"subject","send_at"}],"failed":[{"id","to","subject","error","at"}],"unfiled":[{"id","subject","error"?}]}` | `outbox::{list_scheduled,list_failed,list_append_due}` |
| S4 | `POST /outbox/{id}/send-now` · `/discard` · `/refile` | - | 204 · 204 · `{"filed":bool}` | `outbox::send_now`, `discard_failed` + `compose::undo_after_send`, `worker::retry_unarchived` |
| S4 | `GET /outbox/{id}/resend` | - | `SendIn` prefill + `"uploads":[Upload]` | `resend_routes` core |
| S4 | `POST /threads/{id}/unsubscribe` | - | `{"method":"post"\|"mailto"\|"link","url"?,"moved_to":"done"}` | `compose_extra::unsub_post` core |
| S4 | `PUT /prefs` | known names only: `after_send`, `start`, `undo_seconds`, `theme` | full `Prefs`; 400 `bad_pref` (also for `keymap`) | `prefs::{validate,update}` |
| S4 | `GET /signatures` · `PUT /signatures/{addr}` | `{"markdown","new_mail","replies"}` | `{"items":[Sig]}` · `Sig={addr,markdown,new_mail,replies}` | `db/signatures.rs` |
| S4 | `POST /sync/problems/{id}/retry` · `DELETE /sync/problems/{id}` | - | 204 | `imap_queue::{retry,drop_row}` |

Ops (S3): undo and guards.

| Op | Core | Undo | Refused |
|---|---|---|---|
| mute | `set_muted` + `push_ops` (split `state_routes::mute_core`) | `mute on:false` + `move` to the old container | |
| remind | `set_reminder` (`remind_core`) | `remind` with the old `at` (0 when none) | `at` in the past (`bad_time`) |
| label | `replace_gmail_labels` + `push_ops` | inverse add / remove per thread (one op per distinct diff) | `is_app_label`, `Projects/*`, `Delete/*`, `Size/*` -> `bad_label` |
| project | `projects::set_thread`, add creates via `projects::resolve` | inverse | read-only nested project -> `conflict` |
| delete_after | `workflow/delete_after.rs` (cores of `delete_after_routes::{one,bulk}`) | `restore` = old date, else `days:0` | `days` outside 0..3650 |
| spam / not_spam | `db/workflow.rs` spam fns (`workflow_routes::spam_core`) | the other op | |
| needs | `set_needs_action` | inverse | |
| stack_move | `stack_routes::group_move_core`, `upsert_stack_rule` | `move` ops per old container; the rule stays (as web) | `to == from` |

## 4. Work packages

CI for every WP before hand-back (AGENTS.md): `cargo fmt --all --check`; `cargo clippy --workspace --all-targets --locked -- -D warnings`;
`node scripts/deny.mjs`; `cargo nextest run --workspace --locked --profile ci`; `cargo test --workspace --doc --locked`; `scripts/ci-extra.sh`
(runs the mobile and web `node --test` cores). Mobile WPs also: `(cd mobile && pnpm install && npx tsc --noEmit && npx expo export --platform web)`.
Mobile-only WPs may skip nothing: the Rust steps must still pass (they are fast when nothing changed).
Mock demo for acceptance: `DEMO_MOCK=1 DEMO_MOBILE_DIST=mobile/dist cargo run --release -p email-server --example demo` (base `http://127.0.0.1:8099`, app at `/m/`); fresh demo per script.

### WP-0: bugs + QR pairing + seams · model: opus · first, alone

Goal: leave Demo works, every Close works, Settings is reachable, one pill host; a phone pairs by pointing the Camera at `/security`.

| Part | Files | Work |
|---|---|---|
| B1 back helper | create `M/src/nav/{back-core.ts,back-core.test.ts,back.ts,last-tab.ts}`, `M/src/nav/back-lint-core.test.ts`; modify `M/app/{search,clear,screener,compose,settings,stack}.tsx`, `M/app/thread/[id].tsx` | `backTarget(canGoBack, fallback)`; `goBack(fallback)` on every Close / Cancel / after-send per the r1 table (search `:104`, clear `:107` + `:71`, screener `:76` + `:44`, compose `:146` + `:163`, settings `:28`, stack `:18`, thread `:70`). Fallbacks: search, clear, screener, compose -> last root tab (Dock sets it, default `/today`); settings `/today`; stack, thread `/list`. Lint test: `router.back(` appears only in `src/nav/back.ts` |
| B3 Settings | `M/src/ui/Dock.tsx`, create `M/src/sheets/More.tsx`, `M/src/nav/more-core.ts` (+ test), `M/app/{today,list}.tsx` | Demo chip -> `/settings` ("Demo, open settings"); `⋯` -> More sheet; gear in Today + List headers, rendered also while `home` loads / errors; date long-press removed |
| B4 start mode | create `M/src/data/session-core.ts` (+ test); modify `session.tsx` | `startMode(stored, query)`: `?demo=1` / `?server=` only when nothing is stored; `history.replaceState` strips them |
| B5 leave | `session.tsx`, `M/app/settings.tsx` | `leaveSession()`: `unregisterPush` -> `disconnect()` -> `router.dismissAll()` -> `router.replace('/pair')`; no timer |
| B6 | `M/app/_layout.tsx` | `PillHost` only inside `Overlays`; `onboarding/notify`, `onboarding/lock` in the paired group; `connect` outside both groups |
| QR server | root `Cargo.toml` + `server/Cargo.toml` (`qrcodegen = "=1.8.0"`), `Cargo.lock`, `THIRD_PARTY_LICENSES.md` (`node scripts/licenses.mjs`); create `W/security_routes/qr.rs`; modify `W/security_routes/phones.rs`, `web/src/{auth.ts,auth-core.ts,auth-core.test.ts,security.css}` | `qr::svg(text) -> Markup`: level M, quiet zone 4, one `<path>` from `get_module`, `viewBox` in modules, `currentColor`, `role=img` + `aria-label`. `phones::shown`: `svg.sec-qr` (200px), code, `a.btn[href=kmail://pair?s=<urlencoded base>&c=<CODE>]` "Open on this phone", `button[data-copy=<link>]` "Copy link", `span[data-expires=<unix>]` (text stays "Valid until … UTC" without JS). `auth.ts`: `mm:ss` tick, at 0 adds `.expired` (QR dimmed, "New code" emphasised), copy handler. `no-store` and step-up unchanged |
| Deep link app | create `M/app/+native-intent.tsx`, `M/app/connect.tsx`, `M/src/native/intent-core.ts` (+ test); modify `M/src/native/{pair-core.ts,pair-core.test.ts,pair-scan.tsx}` | `redirectSystemPath`: `kmail://pair?…` -> `/connect?s=&c=`, unknown paths pass through. `pair-core`: `parseLink`, `parsePair` (link, else legacy `<base>#<code>`), `connectPlan(input, session)` -> `fresh` / `same_server` / `other_server` / `demo`. `connect.tsx`: `GET /meta` (`api == 1`), host + "Connect" tap, then `POST /pair`; `same_server` = "Already connected" (code not spent); `other_server` / `demo` = destructive confirm -> `leaveSession` core -> pair; bad link = "This code cannot be used" + "Type it instead". Scanner -> `router.replace('/connect?…')`. Web export: `/connect` shows "Open this link on your phone" and reads no query. The app never logs the URL |
| Seams | section 2 table | stubs only, no behaviour |
| R1 RSVP -> Done (web) | create `server/src/workflow/rsvp_done.rs` (+ unit tests), `web/src/rsvp-done-core.ts` (+ test); modify `W/ai_routes.rs` (`thread_rsvp_inner`, `rsvp`), `W/calendar_routes.rs::rsvp` (thread of the event's invite, when there is one), `W/ai_templates.rs::rsvp_sent`, `web/src/islands/rsvp-rows.ts`, invite card glue | Owner add-on (2026-12-14). Today no RSVP path moves the thread (`ai_routes.rs:254-322` answers only; `rsvp-rows.ts:54` toasts `confirmText` only). New: after a successful answer (accepted / tentative / declined; not `remove`) call `rsvp_done::after_answer(c, thrid) -> Option<Container>` = previous container, moving with `move_thread_core(.., Always::No)` (no implicit rule) plus the usual Gmail mirror; `None` when already Done. JSON adds `"moved":{"from":"needs-answer","to":"done"}` or `"moved":null`; `rsvp_sent` card fragment adds `HX-Trigger: {"rsvp-moved":{"thrid":..,"from":..}}`. Client: toast `"Accepted · moved to Done"` (`Maybe` / `Declined`) with Undo (`toast(msg, undo)`, key `z`, usual seconds); row leaves like `e` (`removeRows`, cursor rule); Undo = `POST /threads/{id}/container` `container=<from>&always=0`, RSVP stays. Same for Shift Y / T / N, chip, row overlay, invite card in the reader (reader advances like Done) |
| R2 RSVP -> Done (API) | `W/api/model.rs` | WP-S3's `POST /api/v1/threads/{id}/rsvp` returns `moved` the same way (S3 reuses `rsvp_done`); mobile M3: pill "Accepted · moved to Done" + Undo = `move` op to `from` |

Tests (R1/R2): `server/tests/rsvp_done.rs` (answer from Needs answer -> Done + `moved.from`; already Done -> `moved:null`; `remove` never moves; undo move with `always=0` writes no rule; calendar path and outbox path both move); `rsvp-done-core.test.ts` (toast text per answer, undo body). Acceptance add: mock demo thread 390, `curl -s -XPOST $B/threads/390/rsvp -d answer=accepted | jq .moved` -> `{"from":..,"to":"done"}`; Playwright: Shift Y on an invite row -> toast with Undo, `z` -> row back in its list, chip still shows Accepted.

Tests: `back-core`, `back-lint-core`, `more-core`, `session-core`, `intent-core`, `pair-core` (new link, legacy, http on a public host refused, userinfo refused, lower-case code, `connectPlan` 4 cases) with `node --test`; `web/src/auth-core.test.ts` (`remaining`, `mmss`, expiry); Rust unit tests in `qr.rs` (module count for a known text, quiet zone, path closes, deterministic) and `phones.rs` (card has svg, `kmail://pair?s=https%3A%2F%2F…&c=`, `data-expires`); `server/tests/api_auth.rs`: code from the link pairs once.

Acceptance:
1. `DEMO_MOCK=1 DEMO_STEPUP=1` demo: `curl -s -L -X POST http://127.0.0.1:8099/security/devices/pair | grep -c 'sec-qr\|kmail://pair?s=\|data-expires'` >= 3; response has `Cache-Control: no-store`.
2. A QR decoder on a screenshot of the card returns the `kmail://pair?…` text (Playwright shot + `jsQR` in the page, or `zbarimg` if present); screens `docs/design/mobile/pair-qr-{light,dark,expired}.png`.
3. `node mobile/e2e/flow.mjs http://127.0.0.1:8099/m/` with new checks: `/m/search` loaded directly, Close -> Today; `/m/compose`, `/m/clear`, `/m/screener` direct, Close -> Today; `/m/?demo=1` -> More -> Settings -> Leave -> Pair, reload -> still Pair; gear visible on Today and List; exactly one pill after an action.
4. `cargo tree -p email-server -i qrcodegen` shows one crate, no deps; `node scripts/deny.mjs` passes.
5. Owner device check (added to `docs/deploy.md`, "Mobile app"): Camera on the QR opens the app at Connect; `/security` on the phone, "Open on this phone".

### WP-S3: server triage API · model: opus

Goal: every thread action, view and send option of r2 section 5 that hangs on existing v1 files.
Files: create `W/api/triage/{mod,config,rsvp,agenda}.rs`, `server/tests/{api_ops2,api_views,api_thread2,api_send2}.rs`; modify the S3 files of section 2.
Tests: per op: effect, Gmail rows in `imap_queue`, `undo` posted back restores the exact state (labels, container, `todo_prev`, reminder, delete date); `label` refusals (5 app-label kinds); `stack_move` + rule; views `spam` / `trash` / `needs-you` / `label` / `project` page by keyset without repeats; `ThreadDoc` `unsub` / `invite` / `projects`; `SendIn` forward re-attaches files, `send_at` lands in scheduled, `after` moves and outbox cancel undoes, `resend_of`; `scope` writes `notify_scope`; `api_guard` over all S3 paths; `model.rs` round-trip per new shape.
Acceptance (mock demo; ids from `curl -s $B/api/v1/list/feed | jq -r '.items[0].id // .items[0].newest.id'`):
- `curl -s -XPOST $B/api/v1/actions -H 'content-type: application/json' -d '[{"op":"label","ids":["'$ID'"],"add":["Receipts"],"remove":[]}]' | jq '.results[0].undo'` is a non-empty list; posting it back removes the label (`GET /threads/$ID`).
- Same round trip for `mute`, `remind`, `project`, `delete_after`, `spam`, `needs`, `stack_move`; `{"op":"label",..,"add":["To do"]}` -> `ok:false`, `bad_label`.
- `curl -s "$B/api/v1/list/label?l=Receipts" | jq '.items|length'`; `/list/spam`, `/list/trash`, `/list/needs-you`, `/list/project?p=Acme` answer `ListPage`.
- `curl -s $B/api/v1/threads/390 | jq '.invite.can_answer,.unsub'`; `curl -s -XPOST $B/api/v1/threads/390/rsvp -H 'content-type: application/json' -d '{"answer":"yes"}'` -> `{"answer":"yes",..}`.
- `curl -s $B/api/v1/config | jq '.labels|length,.notify_scope'`; `curl -s "$B/api/v1/agenda?tzo=-60&days=14" | jq .connected`.
- Web regressions: `web/e2e/v23-b.mjs`, `web/e2e/rule-from-mail.mjs`, `server/tests/{thread_state,delete_after,stack_move,after_send,outbox_resend}.rs` stay green (cores were split).

### WP-S4: server manage API · model: sonnet

Goal: the read / manage routes for the new screens.
Files: create `W/api/manage/{mod,model,activity,projects,rules,senders,outbox,unsubscribe,prefs,signatures,sync}.rs`, `server/tests/{api_rules,api_projects,api_activity,api_outbox,api_settings}.rs`; modify the S4 files of section 2 (core splits only).
Tests: rules CRUD + `bad_rule` text + state / position + preview == apply set (reuse the cases of `tests/rule_from_mail.rs::preview_count_equals_apply_set`) + from-thread candidates (sender checked only); projects create / rename / 409 / contacts; activity shape against seeded `rule_runs` / `action_hours`, three ranges; outbox lists, send-now, discard moves the thread back, refile, resend prefill with uploads; unsubscribe three methods (fake one-click server as `tests/compose_extra.rs`); `PUT /prefs` allow-list (`keymap` refused); signatures; sender-rules paging; category set / clear / domain; sync retry / drop; `api_guard` over all S4 paths; round-trip per shape in `manage/model.rs`.
Acceptance (mock demo):
- `curl -s "$B/api/v1/activity?tzo=-60&range=7d" | jq '.heat.days|length,.rules|length'` (371 days, >= 1 rule).
- `curl -s $B/api/v1/rules | jq '.smart[0].id'`; `curl -s -XPOST $B/api/v1/rules/preview -H 'content-type: application/json' -d '{"conditions":{"match":"all","conditions":[{"field":"from","op":"contains","value":"github"}]}}' | jq .n` > 0; `GET /rules/from-thread/313` has a checked sender candidate.
- `curl -s $B/api/v1/projects | jq '.items[]|select(.name=="Acme")'`; `POST /projects {"name":"Acme"}` -> 409.
- `DEMO_SEND_FAILED=1`: `curl -s $B/api/v1/outbox | jq '.failed|length'` >= 1; `POST /outbox/$ID/discard` -> 204, list empty.
- `curl -s -XPUT $B/api/v1/prefs -H 'content-type: application/json' -d '{"after_send":"done"}' | jq .after_send`; `{"keymap":{}}` -> 400.
- `DEMO_SYNC_PROBLEM=1`: `POST /sync/problems/$ID/retry` -> 204.

### WP-M3: mobile thread actions, sheets, compose · model: opus

Goal: r2 section 4 rows Thread actions, Label picker, Project picker, Remind / Delete in…, Invite card, Attachments, Compose additions, Sender sheet, Multi-select, Gmail search button, kaihuman link.
Files: create `M/src/sheets/{ThreadActions,LabelPicker,ProjectPicker,RuleFromMail,Sender,SendMenu}.tsx`, `M/src/sheets/{actions-core,picker-core}.ts`, `M/src/when-core.ts` presets (remind, delete), `M/src/thread/{Invite,AttChip}.tsx`, `M/src/thread/{att-core,invite-core}.ts`, `M/src/select/{select-core.ts,Bar.tsx}`, `M/src/data/queries-triage.ts`, `M/e2e/m3.mjs`, fixtures `thread-invite.json`, `config.json`; fill `types-triage.ts`, `http-triage.ts`, `fixture-triage-core.ts`, `check-triage-core.ts`; modify the M3 files of section 2.
`ApiTriage`: `config()`, `rsvp(id, answer)`, `agenda(tzo, days)`, `unsubscribe(id)`, `attachmentUrl(msg, n)`, `drafts.list()`, `uploadDel(id)`, `ruleFromThread(id)`, `rulePreview(conditions)`, `ruleCreate(input)`, `ruleApply(id)`, `setCategory(..)`, `search(q, snap, n, gmail?)`. Routes that S4 serves but M3 calls (unsubscribe, rule-from-mail, category) are declared here; M4 imports them, never redeclares.
Rules: every thread op through `runOps` (undo pill); Unsubscribe and RSVP are not undoable: confirm row; destructive rows last, `danger` + `warn` haptic; sheet a11y per r2 section 4; fixture implements every `Op2` with exact undo.
Tests (`node --test`): `actions-core` (rows by thread state: `unsub`, muted, kaihuman configured; labels "Muted, on"), `picker-core` (filter, "Create <typed>", app labels hidden, diff -> one `label` op), `when-core` presets, `att-core` (name, size text, preview vs share by type), `invite-core`, `select-core`, `fixture-triage-core` (each op + undo restores the doc), `check-triage-core` against the new fixtures.
Acceptance: `node mobile/e2e/m3.mjs http://127.0.0.1:8099/m/?demo=1` (fixture back end): open thread -> `⋯` -> Label -> toggle + Done -> chip shown -> undo pill removes it; Mute; Remind tomorrow; Delete in 30 d shows the date; invite thread Accept pressed; attachment chip tap starts a download (web: opens the URL); compose send sheet "Send later" -> pill "Scheduled"; Forward from the reply bar opens compose with `Fwd:`; long-press avatar -> 3 selected -> Done; Rule from mail: count updates, Create -> pill "Rule created · applied to N". Font scale `?fontScale=1.3` shots of each sheet.

### WP-M4: mobile screens · model: sonnet

Goal: screens Activity, Projects (+ project view Mail / People), Labels, Rules (Smart / Senders, editor sheet), Outbox & drafts, Calendar, Spam, Trash, Settings as a screen (+ signature editor).
Files: create `M/app/{activity,projects,project,labels,rules,outbox,calendar,signature}.tsx`, `M/src/activity/{Heat,Arrivals,Report}.tsx` + `heat-core.ts`, `M/src/rules/{rule-text-core,reorder-core,editor-core}.ts` + `Editor.tsx`, `M/src/outbox/outbox-core.ts`, `M/src/calendar/agenda-core.ts`, `M/src/settings/settings-core.ts`, `M/e2e/m4.mjs`, fixtures `activity.json`, `projects.json`, `rules.json`, `outbox.json`, `agenda.json`, `signatures.json`; fill `types-manage.ts`, `http-manage.ts`, `fixture-manage-core.ts`, `check-manage-core.ts`; modify `M/app/{list,today,settings,_layout}.tsx`, `M/src/nav/more-core.ts`, `M/src/data/{queries,prefs}.ts(x)`.
`ApiManage`: `activity`, `projects.{list,create,rename,contacts}`, `rules.{list,update,del,state}`, `senderRules`, `outbox.{get,sendNow,discard,refile,resend}`, `prefsPut`, `signatures.{list,put}`, `syncProblem.{retry,drop}`.
Notes: Spam / Trash / label / project mail = `list.tsx` with `View2` params (swipe right = `not_spam` / `untrash`, no left swipe, no compose button); Today: agenda header -> `/calendar`, problems rows -> `/outbox` or retry / drop; Settings: Account, Notifications (scope via `device.put`, hide content), Mail (after send, start view, undo seconds), Signatures, Look, Lock; rules: regex conditions shown, not editable; reorder also by "Move up / down" accessibility actions; heat map = one element per week column with a summary label.
Tests: `rule-text-core` (same cases as `web/src/rule-text` use: every op, valueless ops, domain, all / any), `reorder-core`, `editor-core` (input -> `RuleInput`, missing label blocks Save), `heat-core` (weeks from `first_day`, level per day, column summary text), `outbox-core` (sections, badge count), `agenda-core` (day groups across DST), `settings-core`, `fixture-manage-core`, `check-manage-core`.
Acceptance: `node mobile/e2e/m4.mjs http://127.0.0.1:8099/m/?demo=1`: More lists nine rows, each opens and Close returns (via `goBack`); Activity range chips switch; Projects -> Acme -> Mail / People; Rules: switch off a rule, reorder, delete with confirm, edit name; Outbox: discard failed, send scheduled now, open a draft; Calendar 14 days; Spam swipe = Not spam; Settings: change "After send", reload, kept. Screens light + dark at 1.0 and one at 1.3.

### WP-Q2: fixtures, flow, screenshots · model: sonnet · after the merge

Files: `M/scripts/fixtures.mjs`, `M/fixtures/**`, `M/e2e/{flow,shots}.mjs`, `docs/design/mobile/**`, `docs/pr-mobile.md`.
Steps: (1) `fixtures.mjs` reads every new route from the mock demo; `check-*-core` tests must pass unchanged (a shape diff is a server or plan bug: report, do not patch); (2) fold `m3.mjs` / `m4.mjs` into `flow.mjs`, run the app against the real `/api/v1` of the mock demo (`/m/` without `?demo=1`) for the same steps; (3) shots of every new screen / sheet, light + dark.
Acceptance: `flow.mjs` passes twice on fresh demos in both back ends; `docs/design/mobile/README.md` lists the new files.

## 5. Merge order and integration

Order: WP-0 (merged before the others branch), S3, S4, M3, M4, then Q2 on the merged branch. One PR.

| Item | Who / how |
|---|---|
| Expected conflicts | `Cargo.lock` (WP-0 only adds a crate; none later), `docs/workflow-api.md`, `M/fixtures/**` (Q2 wins), `M/e2e/flow.mjs` (Q2). No source file has two owners |
| `docs/workflow-api.md`, "Mobile API" | S3 appends "Mobile API v2: triage", S4 "Mobile API v2: manage" (own subsections, curl list each); WP-0 adds "Pairing link" (`kmail://pair?s=&c=`, legacy form) |
| `docs/agents/project.md` | merge session writes one "Mobile v2" entry (files, cores, e2e scripts, gaps); WPs report gaps in their hand-back, they do not edit the file |
| `docs/agents/index.md` | `node scripts/agents-index.mjs` after the plan and after the merge (CI checks it) |
| Licences / deny | WP-0: `node scripts/licenses.mjs`, `node scripts/deny.mjs`, `cargo tree -i qrcodegen`; if M3 adds `expo-document-picker`: exact pin + lockfile in the same commit |
| Owner docs | `docs/deploy.md`, "Mobile app": pairing by QR, device checks (Camera -> app, replace-connection confirm, attachment preview, Files picker); `docs/security/owner-steps.md`: note on the `kmail://` scheme risk (r2 section 6) |
| After the merge | CI steps, `flow.mjs`, web scripts that touch split cores: `web/e2e/{v21-a,v23-b,rule-from-mail,projects}.mjs` |
| Guard hook | template-owned files untouched; `scripts/ci-extra.sh` needs no change (glob covers the new cores) |

## 6. Out (unchanged from r2)

Delete proposals, zero history grid, snippets, send separately, overview, calendar grid / event edit, project axis / merge / delete,
rule runs page, key remap, security pages, export, GitHub, Dev view, AI, zen, whole-folder bulk, categories screen, Android, per-phone notify scope (would be migration 043).
