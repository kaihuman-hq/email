# Mobile v2 round 2: evaluation and decisions

Builds on `mobile2-r1.md` (study). Decisions only, no code. `M/` = `mobile/`, `W/` = `server/src/web/`, `S/` = `server/src/`.
Kept from v1 (`mobile-r2.md`, `mobile-plan.md`): "Ink & paper", floating dock, one-tier swipes, `/api/v1` conventions
(snake_case, ids = decimal strings, unix seconds, absent = omitted, errors `{"error":{"code","message"}}`, pages `{items,next,asof,total}`).
Not verified here (round 3 checks): crate versions on crates.io, whether `/security` loads a script entry, notify scope storage.

## 1. Bugs: decisions

| # | Decision | Shape | Test |
|---|---|---|---|
| B1 | One back helper | `M/src/nav/back-core.ts::backTarget(canGoBack, fallback)` (pure) + `back.ts::goBack(fallback)`; every Close / Cancel / after-send uses it. Fallbacks: search, clear, screener, compose -> last root tab (module var set by Dock, default `/today`); settings `/today`; stack, thread `/list` | `back-core.test.ts`; grep test: `router.back(` only in `src/nav/back.ts` (in `ci-extra.sh` with the other `node --test`) |
| B2 | Dock tabs keep `replace` (tabs are roots) | Search stays dock-less (keyboard); its Close = `goBack(lastTab)` | e2e `flow.mjs`: load `/m/search` directly, Close -> Today |
| B3 | Settings always reachable | Demo chip = `Pressable` -> `/settings` (label "Demo, open settings"); new dock "More" button (section 4) lists Settings; gear in Today + List header (shown also while `home` loads / errors). Long-press on the date removed | e2e: demo -> More -> Settings -> Leave -> Pair |
| B4 | Web start mode | `M/src/data/session-core.ts::startMode(stored, query)`: `?demo=1` / `?server=` count only when nothing is stored; param stripped with `history.replaceState` after use | `session-core.test.ts`; e2e: `/m/?demo=1`, leave, reload -> Pair |
| B5 | One leave path | `leaveSession()` in `session.tsx`: `unregisterPush` -> `disconnect()` -> `router.dismissAll()` -> `router.replace('/pair')`; no timer; the sheet closes because its route is gone | e2e B3 |
| B6 | Side findings, same change | `PillHost` mounted once (in `Overlays`); `onboarding/*` declared in the paired `Stack.Protected`; `DataProvider` remount left alone (no user fault) | pill count = 1 in `flow.mjs` |

## 2. Onboarding: decisions

| Topic | Decision | Why |
|---|---|---|
| Payload | `kmail://pair?s=<urlencoded base>&c=<CODE>` | iOS Camera opens the app from the QR; a custom-scheme URL goes to no server; expo-router gives query params (fragments are not reliable there). Universal links need one associated domain per self-hosted server: not possible |
| Legacy | `parseQr` keeps `<base>#<code>`; new `parseLink(text)` in `pair-core.ts`; `parsePair(text)` = link, else legacy. Both end in `normaliseBaseUrl` + `normaliseCode` | old codes / hand-made QR still work |
| Crate | `qrcodegen = "=1.8.0"` (MIT, zero deps). SVG = one `<path>` built from `get_module` in maud (`W/security_routes/qr.rs`, pure, tested: size, quiet zone 4, level M). `qrcode` rejected: more code than needed, image feature surface | smallest tree; `licenses.mjs` + `deny.mjs` rerun |
| `/security` card | After "Add a phone": QR (inline SVG, 200px, `currentColor` on paper, `role=img` + label), code `ABCD-EFGH`, "Open on this phone" (`a[href=kmail://…]`, for `/security` opened on the phone), "Copy link" (`[data-copy]`), countdown `mm:ss` from `data-expires` (script in the page's own entry; no-JS fallback = today's "Valid until … UTC"), expired = QR dimmed + "New code". `Cache-Control: no-store` stays. Step-up per code stays. Code lost on reload stays (only the hash is stored) | no state change, no migration |
| App handler | `M/app/+native-intent.tsx::redirectSystemPath`: `pair?…` -> `/connect?s=&c=`. New route `M/app/connect.tsx`, outside both `Stack.Protected` groups, so it opens paired or not. It parses with `parsePair`, calls `GET /meta` (`api == 1`), shows host + "Connect" (never pairs without that tap), then `POST /pair` | one code path for Camera, in-app scanner, pasted link |
| In-app scanner | `pair-scan.tsx` -> `router.replace('/connect?…')` (so scan also checks `/meta` and confirms) | closes the r1 gap "scan skips `/meta`" |
| Shared helper | `pair-core.ts::connectPlan(input, session)` -> `fresh` / `same_server` / `other_server` / `demo` | pure, tested |
| Already paired | `same_server`: "Already connected to host" + Done (code not spent). `other_server`: "Replace connection to A with B?" (destructive style) -> `leaveSession` core, then pair. `demo`: "Leave the demo and connect to host?" | no silent switch |
| Bad link | invalid base / code / http on a public host: "This code cannot be used" + "Type it instead" (`/pair`) | |
| Steps | Before: ~9 typed (scan path had nothing to scan). After: 1 open `/security` (step-up), 2 "Add a phone", 3 point the Camera at the QR, 4 tap Connect. Then the two skippable onboarding screens as today | 9 -> 4 |

## 3. Scope

| Feature | Phone value | In / out | Why |
|---|---|---|---|
| Bug fixes B1-B6, QR pairing | H | in | owner goals 1, 3 |
| Thread actions: label, mute, remind, spam, delete in…, project, needs-you toggle | H | in | daily triage; all are ops on existing core fns |
| Attachments open / share | H | in | route exists, chips are dead today |
| Forward; send later; after-send (Done / Waiting) | H | in | `SendIn` fields only |
| Unsubscribe | H | in | one tap, big payoff on feed mail |
| RSVP on invites | H | in | phone is where invites get answered |
| Outbox: scheduled, failed (resend / discard), not filed (retry); drafts list | H | in | a failed send must be fixable on the phone |
| Labels: picker + label list view | H | in | |
| Projects: list, project mail, add / remove thread, create, rename | M | in | reading and filing; People tab as a plain list |
| Rule from mail | H | in | best rule entry on a phone (no typing) |
| Rules list: on / off, delete, reorder (drag), simple edit; sender rules list | M | in | manage, not author; regex only shown, not edited |
| Activity (Home): heat map, report, arrivals, rules at work | M | in | read-only glance |
| Spam / Trash views, restore, not spam | M | in | list views + ops |
| Calendar agenda (14 days, read) | M | in | Today shows only today |
| Settings: prefs write (after send, start view, undo window), notification scope / hide content, signatures (plain edit, toggles) | M | in | |
| Sender category (set from the sender sheet) | M | in, small | no Categories screen; `category:` search covers the list |
| Stack move (whole stack + rule) | M | in | op `stack_move` |
| Sync problems: retry / drop | M | in | shown on Today already, no action |
| Gmail search fallback | M | in | button on an empty result |
| kaihuman quick link | M | in | open URL only |
| Delete proposals, zero history grid, snippets, send separately, overview | L | out | low use on a phone; iOS text replacement covers snippets |
| Calendar grid / event edit, project activity axis, project rename-merge / delete, rule runs page (beyond Activity), key remap, security / passkeys | L | out | desktop work; destructive or pointer-heavy |
| Export, GitHub, Dev view, AI (on-device Nano), zen, whole-folder bulk, categories screen | L | out | no phone value or no platform support |

## 4. Navigation and screens

Dock: Today · Mail · Search + round compose stay. New 44pt "More" icon button (`⋯`, label "More") at the right end of the pill; opens the More sheet. Demo chip becomes a button.
Common rules: every target >= 44pt; text styles scale to Dynamic Type xxxL (rows wrap, no truncation of actions; `allowFontScaling` off only in the dock); sheets = `BottomSheet` with grabber, medium / large detents, swipe down or scrim tap closes, VoiceOver focus moves to the sheet title, `accessibilityViewIsModal`; primary action at the bottom (thumb zone); destructive = `danger` colour + confirm row, never the first item; haptics via `M/src/actions/haptics.ts`: `tick` (toggle / pick), `success` (op done), `warn` (destructive confirm, error); Reduce Motion = fades; every op goes through `runOps` so the undo pill works.

| Screen / sheet | Entry | Kind | Primary gesture | Haptic | A11y |
|---|---|---|---|---|---|
| More | dock `⋯` | sheet (medium) | tap row: Activity, Projects, Labels, Rules, Outbox & drafts (badge = failed), Calendar, Spam, Trash, Settings | tick | rows `role=button`, badge read as "2 failed" |
| Thread actions | thread toolbar `⋯`; long-press a row; swipe stays Done / Later | sheet (medium -> large) | top row of 4 big buttons (Done, Later, Move, To do); list: Label, Project, Remind me, Mute, Delete in…, Create rule, Unsubscribe (if `unsub`), Todo in kaihuman (if configured), Mark unread, Spam, Delete | tick; warn on Spam / Delete | state in labels ("Muted, on") |
| Label picker | Thread actions -> Label; multi-select bar | sheet (large) | search field + checklist, "Create <typed>" row, Done button at the bottom | tick per toggle, success on Done | checkbox role; app labels hidden (`is_app_label`) |
| Project picker | Thread actions -> Project; compose "Project" row | sheet (large) | same list pattern, hue dot + name, "New project" | same | dot is decoration, name read |
| Remind / Delete in… | Thread actions | the shared Later sheet (`askLater`) with other presets (remind: tomorrow, 3 d, 1 w, pick; delete: 7 / 30 / 90 d, Cancel deletion) | tap preset | success | date read in full |
| Invite card | top of thread | inline card | Accept / Maybe / Decline segmented, current answer pressed | success | `role=radiogroup` |
| Attachments | chips under a message | tap = download with progress, then QuickLook / share sheet; long-press = Share | tick | "PDF, 240 KB, opens preview" |
| Activity | More | screen | vertical scroll; heat map scrolls sideways (newest at the right, starts there); range chips 24 h / 7 d / 4 w; rule row expands | tick on chip | each week column = one element with a summary; table alternative: report numbers as text |
| Projects | More | screen: list -> project view (Mail / People segmented) | tap; swipes in Mail as in lists; "+" in header creates | as lists | counts read "12 conversations, 3 unread" |
| Labels | More | screen: list -> `list?label=` (ordinary list) | tap | | |
| Rules | More; Thread actions -> Create rule | screen: segmented Smart / Senders. Smart: switch per row, swipe left Delete, drag handle reorders, tap = editor sheet (name, all / any, condition rows as sentence chips, actions). Senders: search + rows, tap = Allow / Block / target sheet | switch | tick; warn on delete | switch role; reorder also via "Move up / down" actions |
| Rule from mail | Thread actions -> Create rule | sheet (large), 3 parts: "When" candidate chips (sender on), "Do" (Label, Done, Move to…, Delete in…), live "N conversations match"; buttons "Create" + toggle "Also apply to mail already here" | success, pill "Rule created · applied to N" | count is a live region (polite) |
| Outbox & drafts | More; Today problems row | screen, sections Failed, Not filed, Scheduled, Drafts | Failed: Edit and resend / Discard; Not filed: Retry; Scheduled: Send now / Cancel; Draft: open compose, swipe Delete | warn on discard | error text read with the row |
| Compose additions | compose | Send button long-press or `⌄` = send sheet (Send later presets, Send and Done / Waiting); mode Forward from the thread reply bar; Files button (document picker) next to Photos | success on queue | |
| Calendar | More; Today agenda header | screen: day-grouped agenda, 14 days, pull to refresh; "Not connected" state points to the web | none | none | day headers = headings |
| Spam / Trash | More | ordinary list screens; swipe right = Not spam / Restore, left = none; no compose dock button | success | |
| Settings | More, gear, Demo chip | screen (was a sheet): Account (server, Disconnect / Leave demo), Notifications (on, all mail vs important, hide content), Mail (after send, start view, undo seconds), Signatures (per address -> editor screen: plain text area, New mail / Replies switches), Look (theme), Lock | tick | grouped list, switches labelled |
| Sender sheet | tap avatar in thread | sheet: address, "All mail from sender" (search), Category picker (10 chips), Screen: allow / block | tick | |
| Multi-select | long-press avatar in a list | bottom bar: Done, Move, Label, Delete, More | tick on enter | "3 selected" announced |

## 5. API

Rule: an action on thread ids that is undoable = op in `POST /actions`. Outside effects (mail sent, HTTP POST, calendar call), non-thread ids and reads = own route. All new routes sit in `private_routes()` (Bearer scope `api`), handlers in `W/api/<area>.rs`, shapes in `model.rs` + `types.ts` together.

New ops (`Op` enum, each answers `undo`):

| Op | JSON | Reuses | Undo |
|---|---|---|---|
| mute | `{"op":"mute","ids":[..],"on":true}` | `thread_state::set_muted` (+ web mute core: archive, label) | `mute on:false` + `move` back |
| remind | `{"op":"remind","ids":[..],"at":1765000000}` (`0` clears) | `thread_state::set_reminder` | `remind` with the old `at` |
| label | `{"op":"label","ids":[..],"add":["A"],"remove":["B"]}` | `db/workflow.rs::replace_gmail_labels` + `push_ops`; app labels and `Projects/*` refused (`bad_label`) | inverse add / remove per thread |
| project | `{"op":"project","ids":[..],"add":["Acme"],"remove":[]}` | `projects::set_thread` (creates on add via `projects::resolve`) | inverse |
| delete_after | `{"op":"delete_after","ids":[..],"days":30}`; `days:0` cancels; `restore:"YYYY-MM-DD"` (undo only) | `workflow/delete_after.rs` (cores of `delete_after_routes::{one,bulk}`) | `delete_after` with `restore`, or `days:0` |
| spam / not_spam | `{"op":"spam","ids":[..]}` | `db/workflow.rs` spam fns (web `/spam*` cores) | the other op |
| needs | `{"op":"needs","ids":[..],"on":false}` | `set_needs_action` | inverse |
| stack_move | `{"op":"stack_move","key":"..","from":"feed","to":"paper-trail","always":true}` | `stack_routes::group_move_core`, `upsert_stack_rule` | `move` ops per previous container (`move_back`); rule removal not undone (as web) |

Changed shapes:

| Shape | Change |
|---|---|
| `State` | `+ remind_at?: i64`, `+ delete_on?: "YYYY-MM-DD"` |
| `Thread` | `+ projects?: string[]` (omitted when empty); `labels` unchanged (no app / project labels) |
| `ThreadDoc` | `+ unsub: bool`, `+ invite?: {title, start, end, all_day, where?, answer?: "yes"\|"maybe"\|"no", cancelled: bool, can_answer: bool}` |
| `GET /list/{view}` | views `+ spam`, `trash`, `needs-you`, `label` (`?l=<label>`), `project` (`?p=<name>`); flat (no stacks), keyset `after` as today. Reuse `list_spam`, `db/trash.rs`, `needs_action_threads_after`, `label_threads_after` |
| `SendIn` | `mode + "forward"` (re-attaches files, `sender/quote.rs`), `+ send_at?: i64` (`plan_send_at`), `+ after?: "stay"\|"done"\|"waiting"` (`compose.rs::move_in_txn`), `+ project?: string` (`projects::add_pending`), `+ resend_of?: string` (`outbox::take_for_resend`) |
| `SendOut` | `+ send_at?: i64` |
| `DevicePut` | `+ scope?: "important"\|"all"` (writes the server-wide notify scope, `notify_routes::scope`) |
| `GET /search` | `+ gmail=1` (`SearchRaw`), answer unchanged |
| `Api` (types.ts) | `+ attachmentUrl(msg, n)`, `drafts.list()`, `uploadDel(id)` (routes exist) |

New routes:

| Method path | Request | Response | Reuses |
|---|---|---|---|
| `GET /config` | - | `{"kaihuman_url"?:"https://..","calendar":true,"categories":[{"id":"finance","label":"Finance"}],"delete_after_days":[7,30,90],"labels":[{"name":"A","hue":210,"n":12,"unread":2}]}` | `stamp_kaihuman` source, `categories`, `list_labels` minus `is_app_label` |
| `GET /activity?tzo=&range=24h\|7d\|4w` | - | `{"heat":{"first_day":20420,"days":[0,3,..],"levels":[0,2,..]},"report":{"yesterday":R,"week":R},"arrivals":[[t,n],..],"rules":[{"rule_id":"3","name":"..","total":14,"last_at":0,"actions":["Done"],"runs":[{"at":0,"thread":"1","from":"a@b","subject":"..","actions":[".."]}]}]}`; `R = {received,sent,rules,archived,deleted,spam,senders,busiest?:{hour,n},top:[{addr,name,n}],others?:{n,senders},compare?:".."}` | `db/home.rs::{heat,report,arrivals,rule_groups}`, `home::{levels,compare,others}` |
| `GET /projects` | - | `{"items":[{"name","threads","unread_threads","last_at"?,"contacts","hue","editable"}]}` | `projects::list` |
| `POST /projects` | `{"name":"Acme"}` | `{"project":{..}}`; 409 `conflict` | `projects::create` |
| `POST /projects/rename` | `{"from":"A","to":"B"}` | `{"project":{..}}`; 409 on exists / read-only | `projects::rename` (no merge on the phone) |
| `GET /projects/contacts?p=` | - | `{"items":[{"addr","name","sent","recv","last_at","mine"}]}` | `projects::contacts` |
| `GET /rules` | - | `{"smart":[Rule],"sender_total":n}`; `Rule = {"id":"3","name","enabled","position","conditions":{"match":"all","conditions":[{"field","op","value","header"?,"negate"?}]},"actions":[{"type":"add_label","label":"X"}],"summary":"When … then …"}` (serde of `Conditions` / `Action` as stored; id as string) | `smart_rules::list`; summary: port of `rule-text.ts` wording server-side or client core (round 3 picks) |
| `POST /rules` · `PUT /rules/{id}` | `{"name","enabled","conditions","actions"}` (`RuleInput`) | `Rule`; 400 `bad_rule` with the validator text | `smart::validate`, `smart_rules::{create,update}` |
| `DELETE /rules/{id}` | - | 204 | `smart_rules::delete` |
| `POST /rules/{id}/state` | `{"enabled"?:false,"position"?:2}` | `Rule` | `set_enabled`, `move_to` |
| `POST /rules/preview` | `{"conditions":{..}}` | `{"n":14,"threads":["1",".."]}` (ids capped 50) | dry-run path of `apply_to_existing` |
| `POST /rules/{id}/apply` | - | `{"n":14,"threads":[..]}` | `smart_rules::apply_to_existing` + `imap_queue` |
| `GET /rules/from-thread/{id}` | - | `{"facts":{"from_addr","from_name","subject","list_id"?,"to_own"?,"group_key"?,"group_title"?},"candidates":[{"id","label","group"?,"checked","condition":{..}}],"name":".."}` | `smart_rules::mail_facts`, `smart::mail_candidates` |
| `GET /sender-rules?q=&after=` | - | `{"items":[{"addr","decision":"allow"\|"block","target"?,"n"}],"next"}`; change = existing op `screen` | `db/rules.rs`, `sender_stats` |
| `PUT /senders/category` | `{"addr":"a@b","category":"finance"\|null,"domain"?:true}` | `{"category"?:"finance","source":"manual"\|"auto"\|"none"}` | `db/categories.rs` |
| `GET /outbox` | - | `{"scheduled":[{"id","to":[..],"subject","send_at"}],"failed":[{"id","to","subject","error","at"}],"unfiled":[{"id","subject","error"?}]}` | `outbox::{list_scheduled,list_failed,list_append_due}` |
| `POST /outbox/{id}/send-now` · `/discard` · `/refile` | - | 204 (`/refile`: `{"filed":bool}`) | `outbox::send_now`, `discard_failed` + `compose::undo_after_send`, `worker::retry_unarchived` |
| `GET /outbox/{id}/resend` | - | `SendIn`-shaped prefill + `uploads:[Upload]` | `resend_routes` core |
| `POST /threads/{id}/unsubscribe` | - | `{"method":"post"\|"mailto"\|"link","url"?:"https://..","moved_to":"done"}` (`link`: app opens the URL) | `S/unsubscribe.rs` |
| `POST /threads/{id}/rsvp` | `{"answer":"yes"\|"maybe"\|"no"}` | `{"answer":"yes","via":"calendar"\|"mail"}` | `store::rsvp`, outbox RSVP path |
| `GET /agenda?tzo=&days=14` | - | `{"connected":true,"items":[AgendaItem + {"id","answer"?}]}` | `store::events` (as `/home` agenda) |
| `PUT /prefs` | `{"after_send":"done",..}` (known names only) | full `Prefs` | `prefs::{validate,update}` |
| `GET /signatures` · `PUT /signatures/{addr}` | `{"markdown":"..","new_mail":true,"replies":false}` | `{"items":[{"addr","markdown","new_mail","replies"}]}` / the item | `db/signatures.rs` |
| `POST /sync/problems/{id}/retry` · `DELETE /sync/problems/{id}` | - | 204 | `imap_queue::{retry,drop_row}` |

`/meta` stays public and unchanged (`api: 1`: every change above is additive; an old app ignores new fields, a new app treats 404 on a new route as "update the server" text).
Fixture back end (`fixture-core.ts`) gets every new op and route (demo must show all screens); the mock demo serves them from seeded data.

## 6. Risks

| Risk | Mitigation |
|---|---|
| Deep link pairs the phone to an attacker's server (phishing QR) | never auto-pair: `/connect` shows the host, needs a tap; replace of an existing pairing is a second, destructive-styled confirm; https only (http for loopback / LAN as today) |
| Another app registers `kmail://` and takes the code | code is single-use, 600 s, void after 5 misses, 1/s gate; `/security` shows the new device at once + Revoke; documented in owner steps. No fix without universal links |
| Code in a URL gets logged | custom scheme never reaches a server; server never logs the code (today: only "pairing code made"); `/security` answer `no-store`; app does not log the incoming URL; web export ignores `/connect` query (native only) |
| QR readable from a shared screen | same exposure as the code text today; countdown + dim on expiry; step-up per code stays |
| Bearer scope `api` grows (rules, prefs, signatures, outbox) | still no reach to `/security`, passkeys, sessions, config, export; destructive project delete / merge stay web-only; `api_auth.rs` gets one "401 without token" + "cookie ignored" case per new route (table test) |
| `label` op used to forge app state (`To do`, `Snoozed`, `c/*`, `Projects/*`, `Delete/*`) | refused server-side via `is_app_label` / `projects::is_project`; tests |
| `PUT /prefs` writes desktop-only prefs (keymap) | allow-list of names in the API handler |
| Unsubscribe / RSVP are not undoable | confirm row in the sheet; own routes, not ops |
| Expo pins vs pnpm `minimumReleaseAge` | no new native module planned: `expo-linking`, `expo-file-system`, `expo-sharing`, `expo-haptics`, `expo-camera` are pinned already; document picker = the one candidate (`expo-document-picker`, pin the SDK 58 version at least 24 h old; else Files stays out) |
| `+native-intent` is new to the app | pure rewrite fn `intent-core.ts` with tests; unknown paths pass through |
| Web bundle budget (`app.js` 250 KB) | not touched: `/security` is a server page with its own CSS / entry; QR is server SVG |
| Rust tree | one crate, zero deps; `cargo tree`, `deny.mjs`, `licenses.mjs` in the same change |
| Model / types drift over ~25 new shapes | round-trip tests per shape in `model.rs` as today; fixtures regenerated from the mock demo by WP-Q's script |
| Large scope | round 3 splits: S3 (ops + list views + thread doc), S4 (rules, projects, activity, outbox, prefs, QR card), M3 (bugs, More, thread sheets, attachments, compose), M4 (screens), N2 (deep link, files); bugs + QR ship first |

## 7. Migrations

None. Next free stays 043. Pair QR is stateless (same code row); every op and route reads / writes existing tables (`threads`, `smart_rules`, `rules`, `sender_categories`, `signatures`, `app_kv`, `outbox`, `imap_queue`). Notify scope stays server-wide; a per-phone scope would need `devices.scope` (043) and is not planned.
