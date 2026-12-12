# Mobile app round 2: evaluation and design

Round 2 of 3 for the Expo app. Base: `mobile-r1.md`. No code yet. All choices here are decided;
round 3 turns them into work packages. Marks: (unverified) = not confirmed by a source or a test.

## 0. Result in short

- Scope cut from ~12 screens to 7: Pair, Today, Mail list, Screener deck, Thread, Compose, Clear + Zero.
  Search is the seventh-and-a-half (one screen, no operators UI). Settings is one sheet.
- UX: R1 direction A stays, but simpler: no native tab bar (a floating 3-place dock), one-tier swipes,
  Screener deck with two swipe directions, text-first reader without height measuring.
- API: 11 new handlers under `/api/v1` (R1: 14-18) plus aliases of routes that are JSON already. One
  batch `POST /actions` replaces eight per-action JSON variants. One migration (041), not two.
- Auth: pairing code from the web `/security` page instead of a web login inside the app.
- Mock: the demo binary serves `/api/v1` without a token and serves the Expo web export at `/m/`
  (same origin, so no CORS code at all).
- Push stays direct APNs, but notification actions leave v1 (not possible on iOS with
  `expo-notifications` while the app is closed, per its docs).

## 1. Evaluation of R1

| R1 claim | Weak spot | Decision |
|---|---|---|
| 12 screens, large "In (v1)" column | A second full client. Stacks expand + stack actions, invite RSVP, unsubscribe, forward, file attachments, undo send, drafts sync, mute, six "More" views: each is small, together they are months. | v1 = see section 2. Rule: a feature is in when it is needed to reach zero from the phone or to answer one mail. |
| 5 native tabs (Today, Screener, Needs answer, Feed, Search) | Native tabs cannot be customised, have only a basic web fallback (screenshots would show a different bar than the phone) and remount on hide. Screener as a tab is empty most days. Five tabs is the layout of every mail app. | Own floating dock: Today, Mail, Search + a compose button. Screener is a card on Today that appears only when senders wait. Same component on iOS and web. |
| Two-tier swipes (short / long, 4 actions) | Mailbox's known fault (accidental commits); R1 itself names discoverability as Superhuman's fault. Two tiers need a prototype to tune, and there is no device here. | One tier. Right = Done. Left = the "Later" sheet, which also holds To do and Set aside. |
| Screener deck with four swipe directions | Up / down fight the system gestures (home indicator, notification shade) and VoiceOver; four meanings to learn for a screen used a few times a week. | Two directions (right = let in, left = block) + four buttons always visible. Feed and Records are buttons only. |
| "Clear" session as a mode | Good, and cheap: it is the Thread screen with a different footer and a queue. Risk: a second place for the same actions. | Keep. Clear reuses the Thread screen; the queue is Screener senders first, then needs-you, then Needs answer. |
| Feed as large image cards (from B) | Needs the first image of a mail (remote, blocked by default) and a second row design. | Dropped. Feed uses the normal row. |
| 14-18 endpoints, 2 migrations, 2-3 weeks | Counts every action as an endpoint and duplicates routes that are JSON already. | 11 handlers + aliases, 1 migration. About 1.5 weeks with tests (estimate). |
| Sign-in in `ASWebAuthenticationSession` + PKCE | Whether passkeys work inside that session was not confirmed by any source; needs a custom scheme redirect, a code exchange and a new web redirect path. | Pairing code (section 5). No password or passkey ever typed into the app. |
| APNs, content-free by default, actions Done / Snooze | "New mail" without a sender is a notification nobody acts on. Direct APNs goes to Apple only, like every push on iOS. Background actions: Expo docs say the task runs on an action tap "only on Android" when the app is closed. | Sender + subject by default, setting "Hide content". No actions in v1; a tap opens the thread. Badge = `open`. |
| WebView with an injected measuring script | Not confirmed that an injected script runs with page scripts blocked (CSP or `javaScriptEnabled={false}`); needs a device. | No measuring: the WebView is the scroller for the one open HTML message (section 3.5). `javaScriptEnabled={false}`. |
| LegendList or FlashList v2 | No source compares them; web support of both is not stated. | `FlatList` from RN core (pages are <= 60 rows). Swap only after a profile on a device. |
| Offline: read cache + queued actions while open | A queue needs conflict rules for little gain. | Persisted read cache only (TanStack Query, last lists + opened threads). An action without a connection fails with a Retry pill. |
| App Store verdict | Sound for TestFlight internal. Two claims stay unconfirmed: that internal testing skips review (Apple's overview page ties review to external groups only) and that a built-in offline demo needs prior approval. | Verdict kept: internal TestFlight now. Costs: $99 / year, EAS free plan (15 iOS builds a month) is enough. The demo mode is built in from day one, so a reviewed release stays a small step. |
| Tier 2 screenshots: EAS simulator + Maestro | EAS `maestro` job is alpha, not in the free minutes, documents screen recording only. | Deferred until a store listing exists. Tier 1 only. |

Risks that stay: (1) nothing here runs on a real iPhone, so haptics, scroll feel, glass and APNs are
verified by the owner on TestFlight; (2) the Pages proxy must pass `Authorization` and keep SSE open
for a non-browser client (expected, to check in WP 1); (3) text widths differ between Inter (web) and
the phone unless the fonts are bundled, so they are (section 3.1).

## 2. Scope v1 (final)

In: pair + demo, Today, Mail list for every container and for To do / Set aside / Snoozed, stacks as
one row that opens a list of its threads (Done for the whole stack), Screener deck, Thread reader
(text first, HTML on demand, blocked images, attachments open / share), actions Done, Delete, Move,
Later (snooze presets), To do, Set aside, read / unread, Reply, Reply all, new mail (From identity,
signature, recipient suggest, photo attachment), undo send, server drafts (text only), plain search,
Clear session, zero screen + streak, push + badge, Face ID lock, theme.

Out of v1 (v1.1 list, in this order): notification actions, invite RSVP, unsubscribe, forward, mute,
file attachments, send later, calendar. Web only: as in R1.

## 3. UX design

### 3.1 Identity

- Name of the look: "Ink & paper", same tokens as the web (`app.css`): paper background, ink text,
  one accent, light + dark. No coloured header bars, no avatars with photos, no unread counts in bold
  red. The only large number in the app is `open`.
- Type: two bundled fonts so phone and screenshots match. Newsreader (serif) for the date headline,
  thread subjects in the reader and the zero screen; Inter for everything else. Sizes follow Dynamic
  Type; rows grow, never truncate to one word.
- Shape: rows are flat on paper with a hairline; cards (Today sections, deck, sheets) have a 20 px
  radius and no shadow in light mode, a 1 px lighter edge in dark mode. Sender tile = initials or the
  brand tile from the web (`services.rs`), with the activity ring.
- Chrome: one floating dock at the bottom (`GlassView` on iOS 26 when `isGlassEffectAPIAvailable`,
  else a blurred paper pill; plain on web): Today · Mail · Search, and a separate round compose button
  at its right. The dock hides while scrolling down and in Thread, Compose, Clear.
- Motion: springs (Reanimated), 180 ms row leave, list closes the gap, shared-element move from row to
  thread header. Reduce Motion = fades. Nothing loops or pulses.
- Haptics (never the only signal): `selection` when a swipe passes the commit point (once per
  direction), `impact light` on commit and on a deck card landing, `notification success` on a cleared
  section and on zero, `notification warning` when an action fails. None for taps, scroll, tabs.
- Undo: every action shows one pill above the dock for 4 s ("Done · Undo"); a new action replaces it.

### 3.2 Pair (first run)

- Paper screen, serif "Your mail, your server." Two buttons: "Connect to my server", "Try the demo".
- Connect: field "Server address" (https only, the scheme is added; `GET /api/v1/meta` checks it and
  shows the server name), then "Scan the code" (camera, QR from the web `/security` page: URL + code
  in one) or 8 characters typed by hand. A scanned QR skips the address step.
- Then one question each on its own screen: notifications (system prompt only after "Turn on"), Face ID
  lock. Both can be skipped.
- Demo: loads the bundled fixtures (snapshot of the mock server's `/api/v1`, section 6); a small
  "Demo" tag sits in the dock; actions work in memory and reset on restart.
- Errors in words: "No mail server answers at this address", "This code has expired, make a new one".

### 3.3 Today (home)

- Top: date in serif ("Saturday 12"), under it one calm line: "7 open · 2 need you" or "Nothing open".
  Right: a round "Clear" button with a thin progress ring (share of today's open mail already handled).
- Body = cards in fixed order, absent when empty: Screener ("3 new senders" + their tiles, tap opens
  the deck), Agenda (next 3 events as a time strip), Needs you, To do, Due today, No answer yet,
  Problems. Each card shows at most 4 rows + "All 12". Rows inside cards swipe like list rows.
- Pull down = refresh (plus SSE keeps it live). Long-press on the date = settings sheet.
- Empty: the date, "Nothing needs you.", the streak line ("Day 12 at zero") and the next snooze wake.
- First sync (`backfill.done = false`): "Getting your mail · 3,200 so far", no zero credit.

### 3.4 Mail list

- Title is a button: "Needs answer ▾" opens the shelf sheet: Needs answer, Waiting, Feed, Records,
  Done, then To do, Set aside, Snoozed, each with its count. The last choice is remembered.
- Row (two lines, 64 pt): tile, sender + time on line 1, subject then muted snippet on line 2; small
  marks only (attachment, set aside, to do, snoozed-until). Unread = ink weight, read = muted.
- Stack row: stacked tile edge, title, "5 · newest subject". Tap opens the same list screen filtered
  to the stack; swipe right = Done for all (pill says "5 done · Undo").
- Swipe right: Done (in Done: back to Needs answer). The row follows the finger, the paper under it
  turns accent with a check; commit at 35% width or a flick (web values). Swipe left: the row parks at
  -96 pt and the Later sheet rises: Later today, Tomorrow, Weekend, Next week, Pick…, and two wide
  buttons To do, Set aside. Closing the sheet springs the row back.
- Long-press: context menu Move to…, Delete, Read / Unread. `activeOffsetX ±10`, `failOffsetY ±10`.
- Paging: keyset tail on scroll end. Empty state: container icon, one sentence, one button.

### 3.5 Thread

- Header: subject in serif (wraps), sender line, state marks. Older messages are one-line folded
  headers ("Ana · Tue · I will send the contract…"); tap unfolds. The newest message is open.
- Body: plain text is native text (selectable, links tappable). A message with real HTML shows its
  text first with a bar "Show original"; newsletters (bulk senders) open the original at once. The
  original is a WebView that fills the screen under the header and scrolls itself; no script, no
  measuring. Blocked images: bar "Load images" (reloads `?images=1`); tracker chip as on the web.
- Attachments: chips under the message; tap downloads with the token and opens Quick Look / share.
- Footer bar (fixed): Done · Later · Reply (accent). Overflow: Reply all, Move, To do, Set aside,
  Delete, Unread. After Done / Later the next thread of the list slides in (web auto-advance).
- Horizontal edge swipe = back. Opening marks read after 1 s on screen.

### 3.6 Compose and reply

- Reply = sheet over the thread (medium detent, grows to full): To line, body, Send. The quoted mail
  is one folded line "Quoted: Ana, Tue". New mail = full sheet with From (only shown when more than
  one identity), To / Cc with suggestions, Subject, body, photo button.
- Send: sheet drops, pill "Sent · Undo" with a 10 s ring (`undo_until`); Undo reopens the sheet with
  everything. After-send follows the server pref (`after_send`).
- Draft: saved to `/drafts/{key}` (debounced), so it is on the web too. Swipe down = keep draft.

### 3.7 Screener deck

- One card per sender: tile, name, address, "4 mails", up to 3 subjects, category guess, warning line
  when the web would show "Double-check". The next card peeks 8 pt behind.
- Swipe right = let in (Needs answer), left = block. Buttons under the card: Block · Feed · Records ·
  Let in. A tap on the card lists the sender's mails (read-only peek). Counter "2 of 8" above.
- End: the deck closes back into Today's Screener card, which folds away (`success` haptic).

### 3.8 Clear and Zero

- Clear = the Thread screen with a queue: header shows a thin ring and "5 left"; footer is three large
  targets Done · Later · Reply; swipe right / left on the body margin does Done / Later. Screener
  senders come first as deck cards, then needs-you, then Needs answer. Closing (x) leaves at any time.
- Zero: paper screen, the ring closes in one stroke, serif "Zero.", under it "Day 12 · best 31" and
  one muted fact (next wake or "Feed has 9 to read"). One button "Back to Today". `POST /zero/tick`
  with the local day. Shown once per day; later clears end with a quiet pill instead.

### 3.9 Search and settings

- Search: field focused on open, recent searches, results as list rows with the marked excerpt,
  "Did you mean". No operator UI (typed operators work, the server parses them).
- Settings sheet: server + device name, theme, notifications (on, hide content), Face ID lock,
  after-send, "Disconnect this phone" (revokes the token).

## 4. `/api/v1` contract

Rules: JSON in and out; ids (`gm_thrid`, `gm_msgid`) are strings (64-bit); times are unix seconds;
the client sends `tzo` (minutes, as `getTimezoneOffset`). Errors: `{"error":{"code","message"}}` with
400 / 401 / 404 / 409 / 429 / 503. 401 = token gone, the app returns to Pair. Module
`server/src/web/api/` (`mod.rs` router, one file per group); shapes in `api/model.rs` (`Serialize`);
the stack grouping (`Cand`, `Slot`, `group` in `templates.rs`) moves to `workflow/stack_group.rs` and
both the template and the API call it. Documented in `docs/workflow-api.md`, "Mobile API".

### New handlers (11)

| # | Route | Answer | Built on |
|---|---|---|---|
| 1 | `GET /meta` (public) | `{api:1, name, build, demo}` | `web::build_id` |
| 2 | `POST /pair` (public, 1/s gate) `{code, device}` | `{token, device_id}` | `auth_kv`, new `db/devices.rs` |
| 3 | `PUT /device` `{apns_token?, apns_env?, hide_content?}`, `DELETE /device` | `204` | `db/devices.rs` |
| 4 | `GET /home?tzo=` | `Home` | `today::*`, `container_counts_unread`, `needs_action_count`, `parked_counts`, `zero`, `read_backfill`, `calendar::store` |
| 5 | `GET /list/{view}?after=&asof=&n=&stack=` | `{items:[Item], next, asof, total}` | `container_page_at`, `row_meta`, view queries; `view` = container, `todos`, `set-aside`, `snoozed` |
| 6 | `GET /screener` | `{senders:[Sender]}` | Screener rows grouped by sender address |
| 7 | `GET /threads/{id}` (no mark-read) | `ThreadDoc` | `threads::thread_messages`, `wf::thread_info`, `parse::attachments` meta |
| 8 | `GET /messages/{id}/html?images=0|1` | `text/html` (the web's frame document, own CSP, `cid:` as signed URLs) | `message_doc` made `pub(crate)` |
| 9 | `POST /actions` `{ops:[Op]}` | `{results:[{ok, error?, undo?:[Op]}], counts}` | `apply_container`, `set_todo`, `set_pinned`, snooze, `trash`, `screener_decide` core, `group_move` / `group_trash`, `queue_imap` |
| 10 | `GET /search?q=&snap=&n=` | `{items:[Thread], next, did_you_mean?, notice?}` | `db/search.rs`, `search_snap` |
| 11 | `POST /send` (JSON subset of `SendForm`), `DELETE /outbox/{id}` | `{outbox_id, undo_until}` / `204` | core split out of `compose::send` / `cancel` |

Aliases (same handlers, already JSON; mounted under `/api/v1`): `/drafts`, `/drafts/{key}`, `/uploads`,
`/contacts/suggest`, `/zero/tick`, `/events` (SSE), `/messages/{id}/attachments/{n}`, `/prefs.json`,
and `GET /identities` (small new JSON view of `config` identities + `db/signatures.rs`).

### Shapes

```text
Thread  {t:"thread", id, subject, snippet, at, unread, n, container,
         from:{name, addr, mine, tile?}, att, needs, labels:[..],
         state:{todo, aside, snoozed_until?, muted}, stack?:{key,title}, excerpt?}
Stack   {t:"stack", key, title, kind, n, unread, at, newest:Thread}
Item    = Thread | Stack
Sender  {addr, name, domain, n, subjects:[<=3], category?, warn?, thread_ids:[..]}
Home    {open, needs_you, counts:{<view>:{total,unread}}, zero:{streak,best,done_today},
         sync:{backfill_done, stored, last_at}, screener:{senders, tiles:[..]},
         agenda:[{start,end,all_day,title,where?}],
         sections:[{key,title,total,items:[Item],notes?:{<id>:text}}]}
ThreadDoc {thread:Thread, messages:[Msg], reply:{from, to:[..], cc:[..], subject}}
Msg     {id, from:{name,addr,mine}, to:[..], cc:[..], at, read, text, has_html, show_html,
         blocked_images, trackers:[host], attachments:[{n,name,type,size?}]}
Op      {op:"done"|"move"|"trash"|"untrash"|"read"|"unread"|"snooze"|"unsnooze"|"todo"|"aside"
            |"screen"|"stack_done"|"stack_trash", ids?:[..], to?, always?, until?, on?, prev?,
          key?, from?, addr?, decision?:"allow"|"block", target?}
```

`/actions`: each op is one transaction and mirrors to Gmail through `imap_queue` as the web routes do;
a failed op does not stop the next. `undo` is the inverse op list the client can post back (the server
computes it: old container, old `todo_prev`, old snooze). `counts` = the `Home` counters, so the dock
badge and Today need no second call. `move` keeps the web rule: it saves a sender / stack rule unless
`always:false`.

### Auth

- Migration 041 `devices`: `id_hash` PK (SHA-256 of the 256-bit token), `label`, `created`,
  `last_seen`, `apns_token`, `apns_env`, `hide_content`, `last_push_error`. Idle limit 90 days.
- Pairing: `/security` gains "Add a phone" (needs step-up): shows a QR (`<base_url>#<code>`) and the
  8-character code for 10 minutes, single use, stored hashed in `auth_kv` (`pair:<sha256>`). Devices
  are listed there with Revoke.
- `auth::check`: a path under `/api/v1/` accepts only `Authorization: Bearer` (cookies are ignored
  there), gives `Current { scope: "api" }`; scope `api` is valid for `/api/v1/` only. `guard::allowed`
  lets `/api/v1/` pass without `Origin` (no ambient credential, so no CSRF). `/meta` and `/pair` are
  public; `/pair` has its own 1/s gate and a wrong code costs one of 5 tries per code.
- `cid:` images in frame HTML: `/api/v1/messages/{id}/cid/{cid}?exp=&sig=` (HMAC under the per-process
  key of `auth/challenge.rs`, 10 minutes), because a WebView subresource cannot carry the header.
- Push: `push::run_dispatcher` gets a second transport `push/apns.rs` (ES256 JWT with `ring`, `.p8`
  from `[push] apns_key_env`, HTTP/2 `POST /3/device/<token>`, headers `apns-topic`,
  `apns-push-type: alert`); payload `{aps:{alert:{title,body}, badge, thread-id}, thrid}`; 410 drops
  the token. Tested against a local fake like `push_fake_service.rs`.

## 5. Mock mode

- `web::mock::router` already injects a `Current`; with the `/api/v1` module merged into
  `web::routes()` the mock demo answers every API call without a token (`/pair` accepts any code and
  returns `"mock"`; `/meta` says `demo: true`). No server change beyond that.
- Same origin instead of CORS: the demo example serves a directory at `/m/` when `DEMO_MOBILE_DIST` is
  set (static files, SPA fallback to `index.html`; demo example only). The Expo web export uses
  `experiments.baseUrl = "/m"` and, on web, takes the API base from `location.origin`.
- Run: `(cd mobile && pnpm install && npx expo export --platform web)` then
  `DEMO_MOCK=1 DEMO_MOBILE_DIST=mobile/dist cargo run -p email-server --example demo`, open
  `http://127.0.0.1:8099/m/`. Existing switches give the states: `DEMO_ZERO=1` (zero),
  `DEMO_EMPTY=first` (first sync), `DEMO_BULK=n`.
- Fixtures for the in-app demo and for unit tests: `mobile/scripts/fixtures.mjs` reads `/api/v1/home`,
  `/list/*`, `/screener`, 6 threads and one search from a running mock demo into
  `mobile/fixtures/*.json`. The app's API client has two back ends: `http` and `fixture` (in memory).
- Layout: `mobile/` at the repo root (own `package.json`, pnpm, outside the Cargo workspace);
  `mobile/src/api/types.ts` written by hand against `api/model.rs`, checked by a test that parses the
  fixtures.

## 6. Screenshot plan

- Tool: `mobile/e2e/shots.mjs` (Playwright, `devices['iPhone 15 Pro']`, 393x852 at 3x; light and
  dark by `colorScheme`). Needs a fresh mock demo with `DEMO_MOBILE_DIST`. `?frame=1` makes the app
  draw a fake status bar and home indicator and use fixed safe-area insets (47 / 34), web only.
  Mid-gesture shots use CDP `Input.dispatchTouchEvent` (proven in R1). Output `docs/design/mobile/`.

| File | Screen and state |
|---|---|
| `01-pair.png` | Pair, first screen |
| `02-pair-code.png` | Server found, code entry |
| `03-today.png`, `03-today-dark.png` | Today with Screener card, agenda, sections |
| `04-today-empty.png` | Today, nothing open, streak line |
| `05-list.png` | Needs answer with a stack row |
| `06-list-swipe-done.png` | Row mid-swipe right past the commit point |
| `07-list-later.png` | Row parked left, Later sheet open |
| `08-shelf.png` | Shelf sheet with counts |
| `09-deck.png`, `09-deck-swipe.png` | Screener deck, card at rest and mid-swipe |
| `10-thread.png`, `10-thread-dark.png` | Thread, text message, folded older ones |
| `11-thread-html.png` | Original HTML with "Load images" bar (demo thread 6200) |
| `12-reply.png` | Reply sheet over the thread |
| `13-sent-undo.png` | "Sent · Undo" pill with ring |
| `14-clear.png` | Clear session, ring + three targets |
| `15-zero.png`, `15-zero-dark.png` | Zero screen (`DEMO_ZERO=1`) |
| `16-search.png` | Search results with marked excerpt |
| `17-first-sync.png` | "Getting your mail" (`DEMO_EMPTY=first`) |

- Not shown by these: glass, haptics, native sheets' detents, SF system UI. Those are checked on
  TestFlight by the owner (checklist goes into `docs/deploy.md` with the first build).

## 7. R1 open choices: decisions

| # | Choice | Decision | Reason |
|---|---|---|---|
| 1 | Send later in v1 | No | Not needed to reach zero or answer a mail |
| 2 | Offline | Persisted read cache only, no action queue | No conflict rules to write |
| 3 | Sign-in | Pairing code / QR from `/security` | No web login in the app, no unverified passkey path |
| 4 | Push | Direct APNs, sender + subject, "Hide content" setting, no actions | A content-free alert is useless; actions do not run on iOS when closed |
| 5 | Frame height | No measuring; the WebView scrolls itself, scripts off | Removes the one unverifiable part |
| 6 | Swipes | One tier: right Done, left Later sheet (with To do, Set aside) | No accidental long swipes, one thing to learn |
| 7 | Screener gestures | Two directions + four buttons | Up / down clash with system gestures |
| 8 | Distribution | TestFlight internal; Unlisted later | No review needed now |
| 9 | Direction | A, simplified, with Clear as a queue over the Thread screen; no Feed cards | Section 1 |
| 10 | API shape | `/api/v1` module, Bearer only, batch `/actions`, aliases for existing JSON | Fewer handlers, web untouched |
| new | Navigation | Own floating dock, 3 places + compose; no native tabs | Same on phone and web export; Screener is not a tab |
| new | List component | `FlatList` | Works on web; no evidence for the others yet |
| new | Fonts | Newsreader + Inter bundled | Identity, and identical text widths in screenshots |

## 8. Round 3 input

Work packages to plan (order): (1) server `/api/v1` read side + mock + `/m/` + fixtures script;
(2) app shell: theme, dock, Pair + demo, Today, list, `shots.mjs`; (3) `/actions`, swipes, Later sheet,
undo, deck, Clear + Zero; (4) Thread HTML, attachments, compose / send / drafts, search; (5) devices
migration, pairing on `/security`, Bearer in `auth::check`, SSE; (6) APNs, badge, Face ID, EAS build +
TestFlight (owner steps: Apple Developer account, Expo account, bundle id, `.p8` key).
To verify in round 3 or on the first device build: Pages proxy with `Authorization` + SSE; `reqwest`
HTTP/2 to APNs with the pinned crates; `GlassView` fallback; WebView with scripts off renders the
frame document and opens links in the system browser; internal TestFlight without review.
