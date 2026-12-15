# Mobile v2 round 1: study (bugs, desktop gap, onboarding)

Static read of `claude/mobile2-study` @ cc03b0e. Nothing run. Paths: `M/` = `mobile/`, `W/` = `server/src/web/`, `S/` = `server/src/`.

## 1. Bug: cannot leave Demo

Leave path itself is correct: `M/app/settings.tsx:47-48` -> `close()` -> after 200 ms `unregisterPush` -> `session.disconnect()` (`M/src/data/session.tsx:88-99`: clears cache, `kmail.mode`, token, `setMode(null)`) -> `router.replace('/pair')`; `Stack.Protected` flips (`M/app/_layout.tsx:40-54`).

| # | Cause | Where | Confidence |
|---|---|---|---|
| 1 | Settings has no visible entry. Only a hidden long-press (450 ms) on the Today date. Dock "Demo" chip is an inert `View`. List / Search / Thread have no gear. Today header not rendered while `home` loads or errors. | `M/app/today.tsx:55`, `M/src/ui/Dock.tsx:112-116`, `today.tsx:193` | high (main cause) |
| 2 | Bug 2 traps the user on Search (no Dock, no way back to Today, so no way to Settings). | see 2 | high |
| 3 | Web: `?demo=1` / `?server=` read on every full load before the stored mode, so a reload of a demo URL re-enters demo after leaving. | `session.tsx:67-73`, `:140-143` | high (web export `/m/?demo=1`) |
| 4 | iOS: `Sheet` (RN `Modal`, unmounts after 180 ms) inside a `transparentModal` route; route action at 200 ms while guard removes the route. Possible dismissal race. | `M/src/ui/Sheet.tsx:24,35`, `_layout.tsx:49` | low |

Fix: visible Settings entry (Demo chip = `Pressable` -> `/settings`; gear on Today + List header; "Settings" in a "More" sheet); honour `?demo=1` only with no stored mode and strip it after use (`history.replaceState`); leave via `disconnect()` then `router.dismissAll(); router.replace('/pair')`.

## 2. Bug: close button does nothing

Root cause: dock tabs navigate with `router.replace` (`Dock.tsx:91`, `:121`), so Search is the only stack entry; its Close is a bare `router.back()` (`M/app/search.tsx:104`) = no-op, and Search renders no Dock. Nothing covers the button (`DockScrim` `pointerEvents=none`, `PillHost` `box-none`, closed `BottomSheet` returns null).

| Screen | Close control | Affected | Why |
|---|---|---|---|
| search | `app/search.tsx:104` | yes, always | entered via `replace`, bare `back()`, no Dock |
| clear | `app/clear.tsx:107` | on reload / deep link | bare `back()` (auto-end `:71` guarded) |
| screener | `app/screener.tsx:76` | on reload / deep link | bare `back()` (auto-end `:44` guarded) |
| compose | `app/compose.tsx:146` Cancel, `:163` after send | on reload / deep link / push tap | bare `back()` |
| settings | `settings.tsx:28` | no | guarded, fallback `/today` |
| stack | `stack.tsx:18` | no | guarded, fallback `/list` |
| thread | `thread/[id].tsx:70` | no | guarded, fallback `/list` |
| zero, pair, onboarding, sheets | various | no | `replace` / local state |

Fix: one helper `goBack(fallback)` = `canGoBack() ? back() : replace(fallback)`, used by every close; lint-like test greps `router.back()` outside the helper.

Side findings: `PillHost` mounted twice (`_layout.tsx:56` + `src/actions/Overlays.tsx:9`, pills render twice); `DataProvider` keyed on mode remounts Nav + `NativeGate` (lock cover flashes); `onboarding/*` not declared in either `Stack.Protected`.

## 3. Feature gap: desktop vs mobile vs `/api/v1`

Existing `/api/v1` (`W/api/mod.rs:39-70`): `GET /meta`, `POST /pair` (public); `GET /home` (= Today payload), `/list/{view}`, `/screener`, `/threads/{id}`, `/messages/{id}/html`, `/messages/{gm}/attachments/{n}`, `/search`, `/identities`, `/contacts/suggest`, `/prefs.json`, `/events` (SSE); `POST /actions`, `/send`, `/zero/tick`; `DELETE /outbox/{id}`; `/drafts*`, `/uploads*` (aliases); `PUT|DELETE /device`.
`POST /actions` ops: done, trash, untrash, read, unread, unsnooze, move, snooze, todo, aside, screen, stack_done, stack_trash.
Api interface (`M/src/api/types.ts:88-113`) lacks: drafts list, attachment download, upload delete.

| Feature | Desktop | Mobile | /api/v1 | Reuse |
|---|---|---|---|---|
| Home / activity (heat, report, arrivals, rules at work) | `W/home.rs` | no | none | `db/home.rs::{heat,report,arrivals,rule_groups}` |
| Today | `W/today.rs` | yes | `/home` | `db/today.rs` |
| Overview | `W/overview.rs` | no | 4x `/list` | `thread_state::container_page` |
| Containers | `/containers/*` | yes | `/list`, ops | `container_page_at` |
| Screener | `/screener/decide` | yes | `/screener`, op screen | `screener_decide_core` |
| Stacks move / rule | `W/stack_routes.rs` | partial (done / trash) | ops stack_* | `group_move_core`, `upsert_stack_rule` |
| Projects | `W/project_routes.rs` | no | none | `db/projects.rs`, `project_timeline::read` |
| Smart rules list / edit / delete / enable / order | `W/workflow_routes.rs:50-61` | no | none | `db/smart_rules.rs`, `workflow/smart.rs::validate` |
| Rule from mail | `/smart-rules?thread=` | no | none | `mail_facts`, `smart::mail_candidates` |
| Rule apply / dry-run | `/smart-rules/{id}/apply`, `/dry-run` | no | none | `apply_to_existing` |
| Rule runs log | `W/rule_runs_routes.rs` | no | none | `db/rule_runs.rs` |
| Sender rules | `W/rules_routes.rs` | implicit only | none | `db/rules.rs` |
| Delete in… / delete rules | `W/delete_after_routes.rs` | no | none | `workflow/delete_after.rs` |
| Labels set / view | `/threads/{id}/labels`, `/view/label` | read-only marks | none | `db/workflow.rs::{list_labels,replace_gmail_labels,label_threads_after}` |
| Categories | `W/category_routes.rs` | no | none | `db/categories.rs` |
| To do | `/threads/{id}/todo` | yes | op todo, `/list/todos` | `thread_state::set_todo` |
| Snooze | `/snooze` | yes | ops | `snooze_core` |
| Remind | `/remind` | no | none | `thread_state::set_reminder` |
| Mute | `/mute` | mark only | none | `thread_state::set_muted` |
| Set aside | `/pin` | yes | op aside | `set_pinned` |
| Forward, send separately | `/send mode` | no | `SendIn.mode` lacks forward | `sender/quote.rs` |
| Send later / scheduled | `/outbox/scheduled` | no | none | `outbox::{list_scheduled,send_now}`, `plan_send_at` |
| Failed / resend / refile | `W/resend_routes.rs` | Today problems only | none | `outbox::{list_failed,discard_failed,refile}` |
| Snippets | `/snippets` | no | none | `db/snippets.rs` |
| Signatures | `W/signature_routes.rs` | no (typed only) | read via `/identities` | `db/signatures.rs` |
| Attachment download | `/messages/.../attachments/{n}` | chips not tappable (`src/clear/Letters.tsx:84`) | route yes, Api no | `attachments::download` |
| Compose upload | `/uploads` | photos only | alias | `db/outbox_attachments.rs` |
| Inline cid images | `/messages/{gm}/cid/{cid}` | unverified | none | `rewrite_cid_images` |
| Calendar grid / edit | `W/calendar_routes.rs` | no | none | `calendar/store.rs` |
| Agenda | `/agenda` | read-only in Today | in `/home` | `store::events` |
| RSVP | `/threads/{id}/rsvp` | no | none | `store::rsvp` |
| Search operators, did-you-mean | `/search` | yes (no chips) | `/search` | `db/search.rs` |
| Gmail search | `/search?gmail=1` | no | none | `SearchRaw` |
| Settings / prefs write | `/settings` | theme only | read only | `db/prefs.rs::{validate,update}` |
| Drafts list | `/drafts` | no list | alias | `db/drafts.rs::list_new` |
| Unsubscribe | `/threads/{id}/unsubscribe` | no | none | `S/unsubscribe.rs` |
| Spam view / not spam / mark spam | `/spam*` | no | none | `db/workflow.rs::{list_spam,...}` |
| Trash view / restore | `/untrash` | undo only | op untrash | `db/trash.rs` |
| Delete proposals | `/view/proposed`, `/proposals/*` | no | none | `delete_log` |
| Zero history grid | `/zero` | streak only | `/zero/tick` | `db/zero.rs::grid` |
| Push scope pref | `/notify/*` | "next version" | `PUT /device` | `devices::update`, `notify_routes::scope` |
| Security / sessions | `/security` | pair + disconnect | `/pair`, `DELETE /device` | `db/devices.rs` |
| Needs you list / toggle | `/view/needs-action` | Today section only | in `/home` | `needs_action_threads_after`, `set_needs_action` |
| Sync problems retry | `W/sync_routes.rs` | Today section, no retry | in `/home` | `imap_queue::{retry,drop_row}` |
| kaihuman quick link | client | no | n/a (`app_url` needed in `/meta`) | `stamp_kaihuman` |
| Export, Dev view, AI, zen, whole-folder bulk | various | no | none | low phone value |

## 4. Onboarding today

| Step | Where |
|---|---|
| 1 Web `/security`, step-up (passkey) if window closed | `W/security_routes/phones.rs:29-31` |
| 2 Click "Add a phone" (POST `/security/devices/pair`) | `phones.rs:137-143`, `db/devices.rs:236-251` |
| 3 Read `ABCD-EFGH` + plain text `<base_url>#<code>` (no link, no QR) | `phones.rs:94-107` |
| 4 App: "Connect to my server" / "Scan the code" / "Try the demo" | `M/app/pair.tsx:110-112` |
| 5a Typed: address -> Continue (`GET /meta`, `api==1`) -> 8 chars -> Connect | `pair.tsx:81-95`, `session.tsx:120-126` |
| 5b Scan: camera prompt -> `parseQr` -> `connectServer` (skips `/meta`) | `M/src/native/pair-scan.tsx:30-38` |
| 6 `POST /pair {code,device}` -> `{token,device_id}`; token secure store | `W/api/pair.rs:19-24,91` |
| 7 Native: `/onboarding/notify` -> `/onboarding/lock` -> `/today` | `pair.tsx:18` |

Facts: code 8 chars of `ABCDEFGHJKMNPQRSTUVWXYZ23456789`, 600 s, single use, one live, void after 5 misses, stored SHA-256 (`devices.rs:21-27,256-281`); `/pair` 1/s gate -> 429. Total ~9 user steps typed, ~6 scanning (but nothing to scan).
`parseQr` accepts only `<base>#<code>` (`pair-core.ts:39-45`): https, or http for localhost / private IPv4, no userinfo. App scheme `kmail` (`M/app.json:5`); no incoming URL handler anywhere (no `useURL`, `+native-intent`, associated domains). iOS Camera on `https://base#CODE` opens the web login: useless.

QR crate: none in `Cargo.lock`. Candidates (licences allowed by `deny.toml:10`): `qrcodegen` (MIT, zero deps, no renderer; SVG path from `get_module` in ~15 lines of maud) or `qrcode` (MIT/Apache, `default-features=false, features=["svg"]`). Versions to confirm on crates.io.

Gaps: no QR; no deep link handler; Camera-app path useless; scan skips `/meta`; code lost on reload; step-up per code.
