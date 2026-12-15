# Mobile app: implementation plan

Round 3 of 3. Base: `mobile-r1.md` (study), `mobile-r2.md` (design, kept unless section 1 changes
it). No code yet. This file is the contract for the work-package sessions: file ownership, JSON
shapes and pins are fixed here so the packages do not wait on each other.

## 1. Last pass on R2 (checked against the code at `e037e69`)

| R2 statement | Found in the code | Consequence |
|---|---|---|
| Migration 041 | Highest is `040_action_hours.sql`; 041 is free. `db::migrate` applies any missing version. | WP-S2 takes 041 (next free number at merge time if another branch lands first). |
| `message_doc` made `pub(crate)` | Private `fn message_doc(h, gm_msgid)` at `web/templates.rs:1708`. | WP-S1 changes the visibility only. |
| Stack grouping moves out of `templates.rs` | `struct Cand`, `fn group` are private at `templates.rs:849-`; `list_items` / `take_items` are `pub(super)`. | WP-S1 moves `Cand` / `Slot` / `group` to `workflow/stack_group.rs` unchanged; the template calls it. No other session edits `templates.rs`. |
| `/actions` built on `apply_container`, `set_todo`, `set_pinned`, snooze, `trash`, `screener_decide`, `group_move` / `group_trash` | `routes::apply_container(s, id, target)`, `thread_state::{set_todo, set_pinned, snooze, wake}`, `trash::commit(s, id)` are callable. `state_routes::{snooze, unsnooze}` are private `Form` handlers; `routes::screener_decide`, `stack_routes::{group_move, group_trash}` and `move_routes::move_thread` are handlers with the logic inline. | WP-S1 splits a core function out of each of those four handlers (`pub(crate) async fn …_core(s, args) -> AppResult<T>`), the handler keeps its form parsing and markup. Snooze ops call the `db/thread_state.rs` functions + `workflow_routes::push_ops`. |
| `POST /send` core split | `compose::send(State, Form<SendForm>) -> Markup`, `compose::cancel(State, Path) -> Markup`; `SendForm` fields are private. | WP-S1 adds `compose::send_core(s, SendForm) -> AppResult<Sent>` and `cancel_core`; the API builds a `SendForm` (constructor `SendForm::from_api`). |
| Aliases are JSON already | `/drafts*` JSON in and out; `/uploads` raw bytes in, JSON out; `/prefs.json` JSON; `/contacts/suggest` JSON; `/zero/tick` takes a **form** body and answers JSON; `/events` SSE with events `hello`, `new_mail`, `resync`, … | The app posts `/zero/tick` as `application/x-www-form-urlencoded`. All other aliases as R2. |
| `auth::check` accepts Bearer under `/api/v1/` | `check` knows cookies only; no session = redirect to `/login` (or 401 for `hx-request`). `guard::allowed` refuses a non-GET without `Sec-Fetch-Site` unless `Origin` equals `base_url`. | WP-S2: Bearer branch before the cookie lookup, JSON 401 (never a redirect) under `/api/v1/`, guard exemption for `/api/v1/` (cookies are ignored there, so no ambient credential). |
| Mock answers `/api/v1` without a token | `mock::router` = `web::routes()` + a `Current { scope: "full" }`; it has no guard layer. | Holds once the API router is merged into `web::routes()`. API handlers accept scope `full` or `api`. |
| Demo serves `/m/` | The demo is `server/examples/demo.rs` (one file, modules in `examples/demo/`); `tower-http` already has the `fs` feature. | WP-S1 adds `examples/demo/mobile.rs` (`ServeDir` + `index.html` fallback) and one `nest_service` line in `demo.rs`. |
| APNs with `reqwest` | `reqwest =0.13.5` is built with `default-features = false, features = ["json", "rustls"]`; `h2` is **not** in `Cargo.lock`. APNs is HTTP/2 only. | WP-S2 adds the `http2` feature (new crate `h2`, MIT), then `node scripts/licenses.mjs` and `node scripts/deny.mjs`. |

The unverified items of R2:

| Item | Status | How |
|---|---|---|
| Pages proxy passes `Authorization` | Resolved by reading the code | `web/src/proxy-core.ts::cleanHeaders` removes only `x-forwarded-*`, `forwarded`, `x-proxy-auth`; `_routes.json` includes `/*`, so `/api/v1/*` reaches the function. |
| SSE through the proxy for a non-browser client | Resolved by reading the code | The function streams the body (`fetch(new Request(...))`, no buffering); the browser's `/events` uses the same path. `EventSource` cannot send a header, so the app uses `react-native-sse` on iOS and the native `EventSource` on the web export (mock, no token). |
| `reqwest` HTTP/2 to APNs | Partly resolved | The feature is missing (table above). Real APNs delivery stays a device check. The fake-service test runs over HTTP/2 prior knowledge if axum accepts it; else it checks the request over HTTP/1 through an injectable base URL. |
| `GlassView` fallback | Not testable here | Decided in code shape: one `Dock` component, `isGlassEffectAPIAvailable()` ? `GlassView` : `BlurView`; `Dock.web.tsx` is a plain paper pill. Owner checks on TestFlight. |
| WebView with scripts off | Not testable here | `javaScriptEnabled={false}`; links through `onShouldStartLoadWithRequest` (native callback, needs no page script) -> system browser. Web export uses `HtmlFrame.web.tsx` = `<iframe sandbox srcDoc>` (Playwright covers that one). Owner checks the native one. |
| Internal TestFlight without review | Not re-checked from this box | Apple's TestFlight help: internal testers (App Store Connect users, up to 100) get builds without Beta App Review; the first build for an external group is reviewed. Treat as true; cost of being wrong = one review wait. |

UX points made specific (R2 left them open):

- Later presets are computed on the phone (the server has no time zone): port the pure functions of
  `web/src/when.ts` with their tests; the sheet shows the resulting time next to each preset
  ("Tomorrow · Sun 08:00").
- Row times follow the web rule (today = clock, this week = weekday, else day + month).
- Clear ring on Today = `handled_today / (handled_today + open)`; `handled_today` comes from
  `action_hours` (migration 040) for the local day (`tzo`). No ring when both are 0.
- Two pill slots above the dock: action undo (4 s) and send undo (10 s ring). A new action replaces
  only the action pill, never the send pill.
- Stack screen title = stack title + "5 conversations"; its header button is "Done for all".
- A notification tap opens `kmail://thread/<id>`; with Face ID lock on, the lock screen comes first
  and then the thread.
- Demo tag: the word "Demo" in the dock, and the settings sheet says "Demo data. Nothing is sent."
- Working names (owner may change in `app.json` before the first build): display name
  "kaihuman Mail", scheme `kmail`, bundle id `com.kaihuman.mail`.

## 2. Pins

Expo SDK 58. Versions are the ones `expo@58.1.3` lists in `bundledNativeModules.json` (not the
registry's newest: `react-native` 0.89 and `react-native-reanimated` 4.8 exist but are not this
SDK's set). `mobile/package.json` uses exact versions, `packageManager` `pnpm@12.23.0` (as `web/`),
and commits `pnpm-lock.yaml`.

| Package | Version | Package | Version |
|---|---|---|---|
| `expo` | 58.1.3 | `expo-router` | 58.1.0 |
| `react` / `react-dom` | 19.3.0 | `react-native` | 0.88.2 |
| `react-native-web` | 0.21.4 | `@expo/metro-runtime` | 58.0.19 |
| `react-native-reanimated` | 4.7.1 | `react-native-worklets` | 0.13.0 |
| `react-native-gesture-handler` | 3.3.0 | `react-native-screens` | 4.31.0 |
| `react-native-safe-area-context` | 5.11.1 | `react-native-webview` | 14.0.1 |
| `@tanstack/react-query` | 5.108.7 | `@tanstack/react-query-persist-client` | 5.108.7 |
| `@react-native-async-storage/async-storage` | 2.2.0 | `react-native-sse` | 1.2.1 |
| `expo-font` | 58.0.12 | `@expo-google-fonts/inter` / `newsreader` | 0.4.3 / 0.4.1 |
| `expo-haptics` | 58.0.8 | `expo-glass-effect` / `expo-blur` | 58.0.6 / 58.0.6 |
| `expo-secure-store` | 58.0.4 | `expo-camera` (QR) | 58.0.15 |
| `expo-notifications` | 58.1.11 | `expo-local-authentication` | 58.0.3 |
| `expo-image-picker` | 58.0.10 | `expo-file-system` / `expo-sharing` | 58.0.18 / 58.0.24 |
| `expo-constants` / `expo-linking` | 58.0.16 / 58.0.17 | `expo-status-bar` / `expo-splash-screen` | 58.0.6 / 58.0.15 |
| dev: `typescript` | 7.0.2 (as `web/`) | dev: `@types/react` | 19.3.3 |
| dev: `playwright` | 1.63.0 (as `web/`; never run `playwright install`) | | |

Where the SDK lists a `~` range, the pin is the version named in that range. WP-M1 step 0 runs
`npx expo install --check` (it wants `typescript ~6.0.3`; `typescript` is in `expo.install.exclude`, 7.0.2 typechecks the app); if it asks for another patch version, that version is pinned and this
table is corrected in the same commit. No state library, no UI kit, no jest: pure logic lives in
`*-core.ts` files tested with `node --test` (type stripping, as in `web/`).

Rust (WP-S2): `reqwest` gains feature `http2`; a QR crate for `/security` (`qrcode`, SVG output only,
`default-features = false`, exact pin of the newest stable, MIT / Apache). If `deny` refuses it, the
page shows the 8-character code only and the phone takes the address by hand.

## 3. API contract (fixed)

Base `/api/v1`. JSON in and out unless noted. Ids are decimal strings. Times are unix seconds.
`tzo` = minutes as `Date.getTimezoneOffset()`. Auth: `Authorization: Bearer <token>` (mock: none).
Errors: status 400 / 401 / 404 / 409 / 429 / 503 with `{"error":{"code":string,"message":string}}`;
401 sends the app back to Pair. The Rust shapes live in `server/src/web/api/model.rs`; the app's
copy is `mobile/src/api/types.ts`. A change to either needs the same change in the other and in
this section.

```ts
type Id = string;
type View = 'screener'|'needs-answer'|'waiting'|'feed'|'paper-trail'|'done'|'todos'|'set-aside'|'snoozed';
type Container = 'screener'|'needs-answer'|'waiting'|'feed'|'paper-trail'|'done';

interface Who    { name: string; addr: string; mine: boolean; tile?: Tile }
interface Tile   { text: string; hue?: number; svc?: string; ring: 'hi'|'mid'|'lo'|'me' }
interface State  { todo: boolean; aside: boolean; snoozed_until?: number; muted: boolean }
interface Thread { t: 'thread'; id: Id; subject: string; snippet: string; at: number; unread: boolean;
                   n: number; container: Container; from: Who; att: boolean; needs: boolean;
                   labels: string[]; state: State; stack?: { key: string; title: string };
                   excerpt?: string }                 // excerpt: search only, <mark>…</mark> inside
interface Stack  { t: 'stack'; key: string; title: string; kind: string; n: number; unread: number;
                   at: number; newest: Thread }
type Item = Thread | Stack;

interface Counts { [view: string]: { total: number; unread: number } }   // keys = View
interface Home {
  open: number; needs_you: number; handled_today: number; counts: Counts;
  zero: { streak: number; best: number; done_today: boolean };
  sync: { backfill_done: boolean; stored: number; last_at: number };
  screener: { senders: number; tiles: Tile[] };                          // tiles: at most 5
  agenda: { start: number; end: number; all_day: boolean; title: string; where?: string }[];
  sections: { key: 'needs-you'|'todo'|'due'|'stale'|'problems'; title: string; total: number;
              items: Item[]; notes?: { [id: string]: string } }[];       // items: at most 4
  next_wake?: number;
}
interface ListPage { items: Item[]; next: string | null; asof: string; total: number }
interface Sender { addr: string; name: string; domain: string; n: number; subjects: string[];
                   category?: string; warn?: string; tile: Tile; thread_ids: Id[] }
interface Att  { n: number; name: string; type: string; size?: number }
interface Msg  { id: Id; from: Who; to: string[]; cc: string[]; at: number; read: boolean;
                 text: string; has_html: boolean; show_html: boolean; blocked_images: boolean;
                 trackers: string[]; attachments: Att[] }
interface ThreadDoc { thread: Thread; messages: Msg[];                    // oldest first
                      reply: { from: string; to: string[]; cc: string[]; subject: string } }
interface Identity { addr: string; name: string; via: string; default: boolean; signature?: string }

type Op =
  | { op: 'done'|'trash'|'untrash'|'read'|'unread'|'unsnooze'; ids: Id[] }
  | { op: 'move'; ids: Id[]; to: Container; always?: boolean }           // always default true
  | { op: 'snooze'; ids: Id[]; until: number }
  | { op: 'todo'|'aside'; ids: Id[]; on: boolean; prev?: Container }
  | { op: 'screen'; addr: string; decision: 'allow'|'block'; target?: 'needs-answer'|'feed'|'paper-trail' }
  | { op: 'stack_done'|'stack_trash'; key: string; from: Container };
interface OpResult { ok: boolean; error?: string; undo?: Op[] }
interface ActionsOut { results: OpResult[]; counts: Counts; open: number; needs_you: number }

interface SendIn { from: string; to: string[]; cc?: string[]; bcc?: string[]; subject: string;
                   body: string; thread?: Id; mode: 'new'|'reply'|'reply_all';
                   quote: 'below'|'none'; uploads?: string[]; draft_key?: string; tzo: number }
interface SendOut { outbox_id: string; undo_until: number; moved_to?: Container }
```

| Route | In | Out |
|---|---|---|
| `GET /meta` (public) | | `{api: 1, name: string, build: string, demo: boolean}` |
| `POST /pair` (public) | `{code: string, device: string}` | `{token: string, device_id: string}`; 400 `bad_code`, 429 |
| `PUT /device` | `{apns_token?: string, apns_env?: 'sandbox'\|'production', hide_content?: boolean}` | 204 |
| `DELETE /device` | | 204 (token revoked) |
| `GET /home?tzo=` | | `Home` |
| `GET /list/{view}?after=&asof=&n=&stack=` | `n` <= 60, default 40; `stack=<key>` = that stack's threads, flat | `ListPage` (`next` goes back as `after`) |
| `GET /screener` | | `{senders: Sender[]}` |
| `GET /threads/{id}` | does not mark read | `ThreadDoc` |
| `GET /messages/{id}/html?images=0\|1` | | `text/html`, the web's frame document, own CSP |
| `GET /messages/{id}/cid/{cid}?exp=&sig=` (signed, no header) | | image bytes |
| `GET /messages/{id}/attachments/{n}` (alias) | | file bytes |
| `POST /actions` | `{ops: Op[]}` (<= 50) | `ActionsOut`; one result per op, in order |
| `GET /search?q=&snap=&n=` | | `{items: Thread[], next: string\|null, did_you_mean?: string, notice?: string}` |
| `POST /send` | `SendIn` | `SendOut` |
| `DELETE /outbox/{id}` | | 204; 409 `too_late` |
| `GET /identities` | | `{identities: Identity[]}` |
| `GET\|PUT\|DELETE /drafts/{key}`, `GET /drafts` (alias) | as `docs/workflow-api.md`, "Drafts" | same |
| `POST /uploads`, `DELETE /uploads/{id}` (alias) | raw bytes, as the web | same |
| `GET /contacts/suggest?q=` (alias) | | same |
| `GET /prefs.json` (alias) | | same |
| `POST /zero/tick` (alias) | form body `day=YYYY-MM-DD` (fields as the web) | same JSON |
| `GET /events` (alias, SSE) | | any event = the app refetches `home` and the shown list; `resync` also the open thread |

Semantics that the app relies on: `done` in view `done` is sent by the app as `move` to
`needs-answer`; every op is one transaction and mirrors to Gmail through `imap_queue`; a failed op
does not stop the next; `undo` is the inverse op list (the app posts it back unchanged);
`show_html` is true for bulk senders; `text` is always filled (HTML mail: the text rendering).

Mock (`DEMO_MOCK=1`): every route answers without a token; `/pair` accepts any code and returns
`{token: "mock", device_id: "mock"}`; `/meta` has `demo: true`.

## 4. Work packages

Six sessions. Branch names: `claude/mobile-<wp>`; each branches from `claude/funny-cori-gv5q47`
(M2 and N from M1's scaffold commit, see WP-M1 step 0). Every WP: tests first, the repo's CI steps
before "done", one line in `docs/agents/project.md` at the end (the merge session combines them).

```text
S1 ──────────────┐
S2 (on S1's api/mod.rs stub) ─┐
M1 step 0 ─ M1 ───────────────┼─ merge: S1, S2, M1, M2, N, Q
          ├ M2 ───────────────┤
          └ N ────────────────┤
Q (starts when M1 step 0 exists; final run after the merge of S1 + M1 + M2)
```

### WP-S1: server read side, actions, send, mock (Rust) · model: sonnet

Goal: `/api/v1` answers every route of section 3 except `/pair` and `/device`, in the mock demo
and behind the existing cookie auth (Bearer comes with S2).

Owns: `server/src/web/api/{mod,model,home,list,screener,thread,actions,search,send,identities}.rs`,
`server/src/workflow/stack_group.rs`, `server/examples/demo/mobile.rs`, `server/tests/api_*.rs`,
`docs/workflow-api.md` section "Mobile API". Small edits (only these): `web/mod.rs` (merge the API
router), `web/templates.rs` (grouping moved out, `message_doc` visibility), `web/routes.rs`,
`web/move_routes.rs`, `web/stack_routes.rs`, `web/state_routes.rs`, `web/compose.rs` (core
functions split out, handlers unchanged in behaviour), `server/examples/demo.rs` (one line).

Steps: (1) `model.rs` + a serde round-trip test per shape against JSON written from section 3;
(2) stack grouping move, existing list tests stay green; (3) read routes (`home`, `list`,
`screener`, `threads`, `html`, `search`, `identities`) with tests on a seeded db; (4) core splits +
`actions` (test per op: state, queued `imap_queue` row, `undo` restores the old state, a failing op
does not stop the next); (5) `send` / cancel; (6) aliases; (7) `DEMO_MOBILE_DIST` -> `/m/`;
(8) `api/mod.rs` exports `pub fn public_routes()` (only `/meta` now) for S2.

Acceptance: all CI steps; `tests/api_*.rs` cover every route; web tests unchanged and green
(`tests/mock_mode.rs` too); `curl` of each `GET` on a mock demo returns JSON that parses as the
section 3 shape (script `mobile/scripts/fixtures.mjs` from WP-Q does this later; S1 checks by hand
and pastes the command list into the PR text).

### WP-S2: devices, pairing, Bearer, APNs (Rust) · model: opus (auth code)

Goal: a phone pairs with a code from `/security`, calls `/api/v1` with a Bearer token, gets pushes.

Owns: `server/migrations/041_devices.sql`, `server/src/db/devices.rs`, `server/src/web/api/{pair,device}.rs`,
`server/src/push/apns.rs`, `server/tests/{api_auth,apns_fake_service}.rs`, `docs/security/owner-steps.md`
section "Mobile". Small edits: `web/auth.rs` (Bearer branch, JSON 401), `web/guard.rs` (`/api/v1/`
exemption + matrix test rows), `web/session.rs` (scope `api`), `web/security_routes.rs` +
`web/src/security.css` ("Add a phone" card, device list, Revoke; step-up required), `push.rs`
(second transport in the dispatcher), `config.rs` (`[push] apns_key_env`, `apns_key_id`,
`apns_team_id`, `apns_topic`), `system.toml` (secret name only), `server/Cargo.toml`, `Cargo.lock`,
`THIRD_PARTY_LICENSES.md`, `server/src/web/api/mod.rs` (two route lines).

Rules to test first: token = 256 random bits, stored as SHA-256; scope `api` reaches `/api/v1/`
only and a cookie session never authorises `/api/v1/` in production; pairing code 8 characters,
10 minutes, single use, 5 tries, `/pair` 1/s gate; idle limit 90 days (`last_seen`); revoke removes
the row; cross-site browser `POST /api/v1/actions` with cookies = 401; APNs: JWT claims + ES256
signature against the test key, headers, payload `{aps:{alert:{title,body},badge,"thread-id"},thrid}`,
"Hide content" = title "New mail" only, 410 drops the token, other errors land in `last_push_error`.

Acceptance: all CI steps incl. `deny` and the licenses check; `/security` screens (light, dark)
in `docs/design/mobile/security-add-phone-*.png`; mock demo lists two seeded devices.

### WP-M1: app shell, design system, Pair / Today / Mail list / Thread · model: opus (the look is set here)

Goal: the Expo app runs as a web export against the mock demo and on fixtures; four screens done.

Step 0 (first, pushed as its own commit within the first hour; M2, N, Q branch from it):
`mobile/package.json` (section 2 pins), `pnpm-lock.yaml`, `app.json` (`experiments.baseUrl "/m"`,
scheme, bundle id), `tsconfig.json`, `app/_layout.tsx` + one empty route file per screen,
`src/theme/tokens.ts`, `src/api/{types,client,http,fixture}.ts`, hand-written
`fixtures/{home,list-needs-answer,list-feed,list-done,screener,thread-1,thread-html,search,identities}.json`
that follow section 3, and the two pass-through stubs M2 replaces:
`src/gestures/SwipeRow.tsx` (`<SwipeRow item onDone onLater>{children}</SwipeRow>`) and
`src/actions/run.ts` (`runOps(ops: Op[], label: string): Promise<ActionsOut>`). Check:
`npx expo install --check`, `pnpm tsc --noEmit`, `npx expo export --platform web` all pass.

Owns: `mobile/app/{_layout,index,pair,today,list,stack,thread/[id],settings}.tsx`,
`mobile/src/theme/**`, `mobile/src/ui/**` (Row, StackRow, Tile, Card, Dock, Sheet, Pill, Bar, HtmlFrame
`.tsx` / `.web.tsx`, Empty), `mobile/src/api/**`, `mobile/src/data/**` (query hooks, persisted cache,
SSE), `mobile/src/time-core.ts` (+ test), `mobile/fixtures/**` (until WP-Q regenerates them),
`scripts/ci-extra.sh` (one line, below).

`Api` interface (both back ends implement it; screens never call `fetch`): `meta, pair, home, list,
screener, thread, htmlUrl, actions, search, send, cancelSend, identities, draft{get,put,del}, upload,
suggest, prefs, zeroTick, device{put,del}, events(onEvent)`. The fixture back end applies ops in
memory (so Done removes a row and `undo` puts it back) and is the "Try the demo" mode.

Screens per R2 sections 3.1-3.5 and 3.9 (settings sheet). Thread footer and list rows call `runOps`
and `router.push('/compose?thread=<id>&mode=reply')`; M1 does not build swipes, pills, haptics.

Acceptance: `node --test mobile/src/*-core.test.ts mobile/src/*/*-core.test.ts` green (time format,
fixture back end ops, a test that every fixture parses as its type via a hand-written checker in
`src/api/check-core.ts`); `pnpm tsc --noEmit`; web export served at `/m/` by a mock demo shows Pair
-> Today -> list -> thread with real mock data; light and dark; Dynamic Type stand-in: root font
scale 1.3 does not clip rows; no screen calls `fetch` directly (`grep`).

CI: `scripts/ci-extra.sh` gains one line after the web tests,
`node --test mobile/src/*-core.test.ts mobile/src/*/*-core.test.ts` (no install, under a second).
Typecheck and export need `pnpm install` and stay local acceptance checks. `mobile/` is outside
the Cargo workspace, the web build and the Docker image, so nothing else in CI sees it.

### WP-M2: Screener deck, swipes, Clear + Zero, Compose, Search, motion · model: opus (gestures, motion)

Goal: the phone can reach zero and answer a mail.

Owns: `mobile/app/{screener,clear,zero,compose,search}.tsx`, `mobile/src/gestures/**` (SwipeRow,
DeckCard, `swipe-core.ts` ported from `web/src/swipe-core.ts`: 35% / flick), `mobile/src/actions/**`
(`run.ts`, undo pill state, send pill, `haptics.ts`), `mobile/src/sheets/{Later,Move,Shelf}.tsx`,
`mobile/src/compose/**` (recipients, draft debounce `draft-core.ts`, photo upload),
`mobile/src/when-core.ts` (port of `web/src/when.ts` presets + tests), `mobile/src/clear/queue-core.ts`.

Order inside: `run.ts` + pills (unblocks M1's buttons), SwipeRow + Later sheet, deck, Clear + Zero,
compose / reply / drafts / undo send, search. R2 sections 3.4 (swipes), 3.6-3.9.

Acceptance: `*-core` tests (commit threshold, queue order Screener -> needs-you -> Needs answer,
presets at fixed clocks, draft debounce, pill replacement rule); on the web export with the mock
demo: swipe right removes the row and the pill undoes it; Later sheet snoozes; deck let-in / block
with buttons and swipe; Clear ends on Zero with `DEMO_ZERO` off and 3 open threads (script in WP-Q);
reply sends and "Sent · Undo" restores the sheet; Reduce Motion (web: `prefers-reduced-motion`)
shows fades only; every gesture has a button for the same action.

### WP-N: push, lock, build · model: sonnet

Goal: the native-only parts and the first TestFlight build.

Owns: `mobile/src/native/{push,lock,pair-scan}.ts(x)`, `mobile/app/onboarding/{notify,lock}.tsx`,
`mobile/eas.json`, `mobile/assets/**` (icon, splash), `docs/deploy.md` section "Mobile app" (build,
submit, owner's device checklist: glass dock, haptics, WebView links, APNs alert + badge + tap,
Face ID, QR scan, SSE through Pages).

Steps: register for notifications -> `PUT /device`; badge from `open`; tap -> `kmail://thread/<id>`;
`expo-local-authentication` gate on foreground; QR scan with `expo-camera`; `app.json`:
`ITSAppUsesNonExemptEncryption: false`, camera / Face ID usage strings; EAS profiles `development`
(simulator), `production`. Every native module call sits behind `Platform.OS !== 'web'` so the web
export never loads it.

Acceptance: web export still builds and the Q script still passes; `pair-core.ts` test (QR payload
`<base_url>#<code>` parsing, hand-typed address normalising); the deploy doc lists each owner step
with the exact command. The build itself is an owner step (needs the Apple and Expo accounts).

### WP-Q: fixtures, screenshots, e2e · model: sonnet

Owns: `mobile/scripts/fixtures.mjs`, `mobile/e2e/{shots,flow}.mjs`, `mobile/src/ui/Frame.web.tsx`
(`?frame=1`: fake status bar, home indicator, insets 47 / 34), `docs/design/mobile/**`.

Steps: (1) `fixtures.mjs` reads the routes from a running mock demo into `mobile/fixtures/*.json`
(replaces M1's hand-written ones; the type-check test must stay green, a diff in shape is a bug in
S1 or in section 3 and is reported, not patched over); (2) `flow.mjs`: Pair (mock code) -> Today ->
list -> swipe Done -> undo -> thread -> reply -> send -> undo -> deck -> Clear -> Zero, on a fresh
mock demo, exit code 1 on a miss; (3) `shots.mjs`: the 17 files of R2 section 6, light + dark where
listed, mid-gesture shots with CDP `Input.dispatchTouchEvent`.

Run line (in the script header): `(cd mobile && pnpm install && npx expo export --platform web)`,
`DEMO_MOCK=1 DEMO_MOBILE_DIST=mobile/dist cargo run --release -p email-server --example demo`,
`node mobile/e2e/flow.mjs http://127.0.0.1:8099/m/`. Uses the box's Playwright + Chromium.

Acceptance: `flow.mjs` passes twice in a row on fresh demos; 17 + dark screenshots committed; a
short `docs/design/mobile/README.md` lists each file and what the web export cannot show.

### Merge order and conflicts

S1, S2, M1, M2, N, Q. Expected conflicts: `server/src/web/api/mod.rs` (S1 / S2: route lines),
`docs/agents/project.md` and `docs/agents/index.md` (regenerate with `node scripts/agents-index.mjs`),
`mobile/app/_layout.tsx` (M1 / N: provider lines), `mobile/fixtures/**` (Q wins). After the merge:
CI steps, `flow.mjs`, the web acceptance scripts that touch moved code (`web/e2e/v21-a.mjs`,
`v23-b.mjs`, `fix-wp1.mjs`), then one PR.

## 5. App Store acceptance (for the owner)

Verdict: fine for TestFlight internal now; a public or unlisted listing is realistic later, with one
review round of risk. Nothing in the design blocks either.

- Internal TestFlight: no review; testers must be users of the App Store Connect team (up to 100).
  A build expires after 90 days, so a new build is needed at least every 3 months.
- A reviewed release (external TestFlight, Unlisted, or public) is judged on:
  1. Access for the reviewer (2.1): the app needs a self-hosted server. The built-in "Try the demo"
     mode covers it; name it in the review notes. Clients of self-hosted servers are an accepted
     kind of app.
  2. Minimum functionality (4.2): native screens, gestures, push; not a wrapped website. Low risk.
  3. Privacy (5.1): a privacy policy URL and the "data not collected" label are needed (mail goes
     from the phone to the owner's server only; pushes pass Apple). With "Hide content" off, sender
     and subject are in the push payload: say so in the policy.
  4. Encryption: HTTPS only, `ITSAppUsesNonExemptEncryption = false` (WP-N sets it).
  5. Name and icon: no "Gmail", no Google or Apple marks (the app talks to the own server, not to
     Gmail). "Mail" alone can be refused as too close to Apple's app.
  6. No account creation in the app, so the account-deletion rule does not apply; "Disconnect this
     phone" exists.
- Risks that stay: a reviewer who ignores the demo mode (answer: review notes + a short video);
  push content rules if a lock-screen preview shows mail text (the setting exists); a single
  developer account holds the APNs key, so the key must not leave Fly secrets.

Owner steps (exact commands land in `docs/deploy.md` with WP-N):

1. Apple Developer Program (99 USD / year); an Expo account (free plan is enough).
2. App Store Connect: new app, bundle id `com.kaihuman.mail` (or the chosen one, then `app.json`).
3. APNs auth key (`.p8`): note Key ID and Team ID; `fly secrets set -a kaihuman-email APNS_KEY=…`;
   add `[push] apns_key_id`, `apns_team_id`, `apns_topic` to the config.
4. `cd mobile && eas login && eas build -p ios --profile production && eas submit -p ios`.
5. Add yourself as internal tester, install from TestFlight, open `/security` on the web, "Add a
   phone", scan the code.
6. Run the device checklist in `docs/deploy.md`; report misses (they are the items section 1 could
   not test here).

## 6. Open after v1

Notification actions, invite RSVP, unsubscribe, forward, mute, file attachments, send later,
calendar (R2 section 2 order). Android is not planned; nothing in the app blocks it except APNs.
