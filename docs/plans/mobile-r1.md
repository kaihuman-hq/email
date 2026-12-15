# Mobile app round 1: study

Native app (Expo / React Native, iOS first, Android ok) for this email client. Round 1 of 3: findings and
open choices. No code yet. Marks: **[R]** = recommendation, (unverified) = from memory, not checked.

## 0. Short answers

- Product: the phone app is a triage and reply tool, about 12 screens. Everything keyboard-, rules- and
  admin-shaped stays on the web.
- Backend: reads are HTML only. A thin `/api/v1` over the existing db functions is feasible; about
  14-18 JSON endpoints plus Bearer device tokens and a native push branch. 2-3 weeks of server work.
- UX: three directions in section 3. **[R]** "Today + Deck": Today as home, Screener as a card deck,
  lists with two-tier swipes, a "Clear" session tied to the inbox-zero game.
- App Store: acceptable. Start with TestFlight internal (no review). A public or unlisted release needs
  an always-on demo server (guideline 2.1 is the one high risk).
- Screenshots: Expo web export + Playwright at iPhone size works in the cloud box (tried, section 5).
  Good for layout and gesture logic, not pixel-true iOS (no glass, no native tabs, no SF font).

## 1. Product: what the app needs

### What exists on phones today (web, <= 720px)

- Tab bar: Screener, Needs answer, Today, Feed, More (sidebar as bottom sheet). FAB = compose.
- Swipe on rows (`touch.ts`, `swipe-core.ts`): 10px axis lock, right = Done, left = snooze picker,
  commit at 35% width or a flick (>= 30px and > 0.5 px/ms), spring back 220 ms. Not on Screener rows,
  stack heads or while selecting.
- Reader: Done / Delete auto-advance; inline reply with reduced fields.
- Weak spots a native app fixes: needs an open tab for notifications (iOS: home-screen install),
  no haptics, web scroll physics, hover-only row actions, no offline view, Screener is a plain list.

### Model the app must keep (unchanged, server is the truth)

- One container per thread: Screener, Needs answer, Waiting, Feed, Records (paper-trail), Done.
- Overlays: To do, Snoozed, Set aside (Gmail star), Muted, reminder. Stacks group machine mail.
- Today: Agenda, Needs you, To do, Due today, No answer yet, Problems.
- Inbox-zero game: open = Screener + Needs answer + flagged; streak by local day (`POST /zero/tick`).
- The server has no time zone: the client computes all times and sends `tzo` / unix seconds.

### Scope

| In (v1) | Later | Dropped (web only) |
|---|---|---|
| Today (home), Screener, Needs answer, Feed | Calendar grid + event editing | Keyboard layer, palette, remap, help |
| Waiting, Records, Done, To do, Set aside, Snoozed (one "More" screen) | Labels picker, label views | Zen, Overview quads, preview pane, rail |
| Thread reader: sanitized HTML, fold, blocked images + "Load images", tracker chip, attachments open / share | Bulk select | Rule editor, smart rules, rule from mail, rule log |
| Actions: Done, Delete, Move, Waiting, Snooze, Set aside, To do, Mute, read / unread, unsubscribe | Projects, categories, Home heat map | Dev view, exports (zip, GitHub, timeline), kaihuman link |
| Stacks: expand, Done / Delete whole stack | Send later, snippets, follow-up reminder | Signatures editor, identities page, Security page |
| Reply, Reply all, Forward, new mail; From identity + signature; recipient suggest; attachments (photo, file); undo send | Search operators UI, Gmail search | Delete proposals, Sync problems page, Spam view |
| Server drafts (same `/drafts` as the web, so a draft moves between devices) | On-device AI (Apple models) | Instant intro, send separately |
| Search (plain text, recent, "Did you mean") | Share extension ("mail this") | Settings beyond theme / notify / after-send |
| Push (APNs) with actions Done / Snooze; app badge = open count | Widgets, Siri intents (`expo-app-intents`, alpha) | |
| Invite chip: Accept / Maybe / Decline | Android passkeys | |
| Inbox-zero streak + reward | | |
| Sign-in: server URL + passkey / password; Face ID lock; demo mode | | |

Open choice 1: Send later in v1? **[R]** no; the outbox field exists (`send_at`), add it in v1.1.
Open choice 2: offline. **[R]** read-only cache of the last lists and opened threads, actions queued only
while the app is open (no background sync engine in v1).

## 2. Backend fit

### What is JSON today

- Always JSON: `/contacts/suggest`, `/prefs.json`, `/projects.json`, `/drafts` + `/drafts/{key}`
  (rev, 409), `/uploads`, `/zero/tick`, `/notify/*`, `/push/*`, `/calendar/events*`, passkey ceremonies.
- JSON with `Accept: application/json`: `/groups*`, `/needs-action`, `/labels*`, `/threads/{id}/labels`,
  `/threads/{id}/container` (`Moved`), `/threads/{id}/read`, `/trash`, `/untrash`, `/outbox/scheduled`,
  `/outbox/{id}/send-now`, `/snippets`, `/threads/{id}/unsubscribe`, `/sync/problems`.
- HTML only: every read the app lives on (`/containers/{c}`, `/threads/{id}`, `/search`, `/sidebar`,
  `/today`, `/view/*`, `/zero`), plus `/send`, `DELETE /outbox/{id}`, `/screener/decide`, snooze, remind,
  mute, pin, todo, `/groups/move|trash`.

Parsing the HTML is not an option (stack structure lives in `templates::list_items`, markup changes
often). Many row types already derive `Serialize` (`ThreadRow`, `MessageRow`, `Moved`, `Tick`).

### Gap list (new `/api/v1`, same handlers' db calls)

| # | Endpoint | Built on | Size |
|---|---|---|---|
| 1 | `GET /containers/{c}` rows + stacks + keyset `next` | `thread_state::container_page_at`, `row_meta`; stack shape must move out of the template | L |
| 2 | `GET /threads/{id}` meta, messages, attachments, frame HTML; no mark-read side effect | `threads::thread_messages`, `message_doc`, `wf::thread_info` | L |
| 3 | `GET /search` (snapshot tails) | `db/search.rs`, `search_snap` | M |
| 4 | `GET /today?tzo=` | `db/today.rs`, `calendar::store` | M |
| 5 | `GET /counts` (containers, needs you, to do, parked, zero) | `container_counts_unread`, `parked_counts` | S |
| 6 | `GET /views/{todos,set-aside,snoozed}` | existing view queries | S |
| 7 | `POST /send`, `DELETE /outbox/{id}` as JSON (`{outbox_id, undo_until}`) | shared core split from `compose::send` | M |
| 8 | JSON replies for snooze, mute, pin, todo, screener decide, stack move / trash | existing handlers + negotiation | S each |
| 9 | Auth: device token issue / list / revoke | new table, `auth::check` | M |
| 10 | Push: `POST|DELETE /devices` + APNs / Expo branch in `push_all` | `push.rs`, `notify_routes::compute` | M |
| 11 | `GET /identities.json` (From options, signatures) | `config`, `db/signatures.rs` | S |

Estimate: 14-18 endpoints, 2 migrations (device tokens, device push), 2-3 weeks including tests and
`docs/workflow-api.md`. The web client is not touched.

### Auth

- Today: cookie session only (`__Host-mail_session`, SHA-256 in db, 7 d idle / 30 d absolute); no CSRF
  token, `guard.rs` checks `Sec-Fetch-Site` / `Origin`; no `Authorization` header anywhere. Direct hits
  on Fly answer 404 behind the Pages proxy secret, so the app talks to the public host.
- **[R]** device tokens: `Authorization: Bearer <256-bit>`, hash stored, label = device name, long life
  (idle 90 d), listed and revocable on `/security`, scope `api`; Bearer requests skip the Origin guard
  (no ambient credential, so no CSRF), keep the 1/s login gate.
- Sign-in flow, open choice 3:
  a. **[R]** password or passkey in an `ASWebAuthenticationSession` (the web `/login`), server redirects
     to `email://auth?code=` and the app exchanges the one-time code for a device token (PKCE). Reuses
     the web WebAuthn path unchanged (rp id and origin stay the site), no associated-domains file needed.
  b. Native passkey API (`ASAuthorization`): nicer sheet, needs `apple-app-site-association` on the
     host and the verifier to accept the app; Android origin (`android:apk-key-hash`) is rejected today.
  c. QR / pairing code shown on the web `/security` page: simple, good as an extra path later.
- Token stored in the Keychain (`expo-secure-store`); optional Face ID lock on app open.

### Live updates and push

- Foreground: SSE `GET /events` (`new_mail`, `thread_updated`, `outbox_status`, `draft-changed`,
  `cal-changed`, `resync`) works once Bearer is accepted. RN has no `EventSource`; `expo/fetch` streaming
  or `react-native-sse`. Reconnect + catch-up as in `live.ts`.
- Background: Web Push does not reach a native app. The dispatcher (`push::run_dispatcher`) already
  computes "should notify" and title / body; add a second transport. Open choice 4:
  a. **[R]** direct APNs from the server (`.p8` key, ES256 JWT with `ring`, HTTP/2 to
     `api.push.apple.com`): no third party sees anything, one new secret. Send a visible alert with
     `mutable-content` and only `thrid` + generic text by default; a setting allows sender + subject.
  b. Expo push service: less code, but mail metadata passes through Expo's servers. Rejected for
     privacy unless content-free.
- Notification actions "Done" and "Snooze 3 h" call the API in the background; badge = zero-game `open`.

### Message HTML

Web: sandboxed iframe + CSP + image blocking. Native: `react-native-webview` with
`javaScriptEnabled={false}`, `originWhitelist`, the server's `message_doc` as source, links opened in
the system browser, auto-height by a measured document (needs a tiny injected script, so open choice 5:
allow script only from our own injected snippet with a strict CSP **[R]**, or estimate height
server-side). `cid:` and attachments need the Bearer header: fetch through the app, not from the frame.

## 3. UX: research and directions

### What the research says

- HEY: the model (Screener, Imbox / Feed / Paper Trail, Set Aside, Reply Later) is loved; the iOS app
  is a wrapped web app and reviews say so. A fast native take on the same ideas is the opening.
- Superhuman iOS: left = Done, right = Remind; a triage bar under an open message; its own redesign
  post names gesture discoverability as the fault it had to fix.
- Mailbox (2013): short swipe = archive, long swipe = a different action, snooze sheet, inbox-zero
  photo. Complaints: accidental commits; snooze becomes "defer everything".
- Card triage (Triage, Chuck, Zero): fun, but stays a secondary "sweep" tool; one card per mail loses
  the overview. Sweeping by sender / group scales better than by message.
- Spark: smart inbox groups + sender gatekeeper: shows grouping is expected now, not new.
- HIG haptics: three kinds (selection, impact, notification); overuse dilutes; never the only signal.
- Not found (searches empty): Things 3 / Linear gesture details, Shortwave / Notion Mail mobile.

### Stack **[R]**

Expo SDK 58 (RN 0.88, New Architecture only), Expo Router with native tabs (stable in 58;
`minimizeBehavior`, `BottomAccessory`), `expo-glass-effect` for chrome on iOS 26 with a plain fallback
(check `isLiquidGlassAvailable`, Reduce Transparency), Reanimated 4.7 + worklets, Gesture Handler 3,
`expo-haptics`, LegendList or FlashList v2 (pick in round 2 by a scroll test), TanStack Query for
cache + optimistic actions, `expo-secure-store`. Rows are custom `Gesture.Pan` (not the stock
Swipeable): `activeOffsetX ±10`, `failOffsetY ±10` so scroll wins, as on the web.

### Shared rules for every direction

- Every action is optimistic with an undo pill (4 s), same as the web toasts.
- Haptics: `selection` when a swipe crosses a tier, `impact light` at commit, `notification success`
  only for inbox zero / a cleared section; none on scroll or taps.
- No unread-count anxiety: the only number shown large is "open" (the game's count).
- One accent, "Ink & paper" tokens from the web (`app.css`), light + dark, Dynamic Type.

### Direction A: "Today + Deck" **[R]**

- Home = Today: sections as short cards (Agenda strip, Needs you, To do, Due today, No answer yet).
  The app opens on "what needs me", not on a list of everything.
- Screener = a deck: one sender per card (avatar, name, address, count, 2-3 subjects, category guess).
  Swipe up = allow to Needs answer, right = Feed, left = Records, down = block; buttons under the card do
  the same (discoverable, VoiceOver). A card is a sender, not a mail: 30 new mails are often 8 cards.
- Lists (Needs answer, Feed, Records, Waiting): two-tier swipes. Right short = Done, right long =
  To do. Left short = Snooze sheet (Later today, Tomorrow, Weekend, Next week, pick), left long = Set
  aside. Colour + icon + label change at each tier, haptic tick on crossing. Stack heads swipe too
  (whole stack Done), tap expands in place.
- Tabs: Today, Screener (badge), Needs answer, Feed, Search (detached search tab role). Waiting,
  Records, Done, To do, Set aside, Snoozed live behind a header "More" sheet on Today.
- Why: uses the product's two strongest ideas where a phone is best (decide fast, see the day), keeps
  ordinary lists where overview matters. Cards only where they scale.

### Direction B: "Lanes"

- No tabs. One horizontal pager of lanes in fixed order: Screener, Needs answer, Waiting, Feed, Records.
  A thin lane strip at the top shows position and open counts; horizontal swipe on the header or two
  fingers changes lane; rows keep left / right swipes.
- Moving mail = drag a row to the screen edge to drop it into the neighbour lane (long-press lifts).
- Feed lane renders as a reader (large cards with the mail's first image and text), not rows.
- Why: makes the container model spatial and unique. Risk: row swipes and lane paging fight over the
  same axis; drag-to-lane is slow for 20 mails; no home for Today. Higher build risk.

### Direction C: "Clear" (one at a time)

- The app is a session: "12 open · about 4 min". One thread fills the screen (full reader), a bottom
  triage bar with four large targets: Done, Reply, Later, To do. After each action the next thread
  slides in; a progress ring fills; the end state is the inbox-zero screen with the streak.
- Lists exist only as an index (pull down) and search.
- Why: closest to the game, calm, almost no chrome. Risk: loses the overview (the known card-triage
  complaint), poor for "find that mail now", tiring for Feed.

### Recommendation

A as the app, with C's session as a mode inside it: a "Clear" button on Today and Needs answer starts
the one-at-a-time run over Screener + Needs answer + needs-you (the zen idea from the web, `g z`), and
ends on the zero screen (streak, best, a quiet animation; `notification success`). B's reader-style
Feed is worth taking as the Feed row style (larger two-line cards) without the lanes.
Open choice 6: tier mapping of the swipes (above is the proposal; round 2 tests it in a prototype).
Open choice 7: Screener gesture set, four directions or two (allow / block) plus a destination row
of buttons. **[R]** four directions with buttons always visible; fall back to two if tests show misfires.

## 4. App Store

Verdict: Apple accepts this kind of app. Clients for a user's own server are on the store (Home
Assistant, Nextcloud, Immich, Jellyfin, Delta Chat; their listings were not re-checked). Email is not
one of the categories 4.3 names as saturated. The real risk is 2.1, and it only exists for a reviewed
release.

| Guideline | Risk | Mitigation |
|---|---|---|
| 2.1 completeness, demo access | high (public / unlisted / external beta), none (internal TestFlight) | Always-on hosted demo server (mock mode, fake data, nightly reset) with URL + login in the review notes and a "Try the demo" button on the sign-in screen. Rejections of self-hosted apps happen when the backend is not reachable during review. A built-in offline demo needs Apple's prior approval. |
| 4.3(b) duplicates | low-medium | Listing and review notes lead with Screener, containers, Today, the zero game; never "a Gmail client". |
| 4.2 minimum functionality | low-medium | Fully native UI, APNs, Face ID lock, share sheet. The message body WebView is content, not the app. |
| 5.1.1(i) privacy policy, labels | medium, easy | Policy page: app collects nothing, stores URL + token in the Keychain, no analytics. Label "Data Not Collected". Direct APNs keeps that true. |
| 5.1.1(v) account deletion | low | No sign-up in the app; say so in the notes. |
| 4.8 login services | low | Own password / passkey only. No "Sign in with Google" in the app. |
| 2.5.2 / OTA | low | EAS Update for fixes only (unverified how strict). |
| Privacy manifest | low | Expo generates it; declare extras in `ios.privacyManifests`. |
| ATS | low | HTTPS only for the server URL. |

Google: restricted Gmail scopes and the yearly CASA assessment apply to OAuth API access. The mail path
here is IMAP + SMTP with an app password, so they do not apply (inference from the policy's wording, it
does not address non-OAuth access). The calendar scope in use (`calendar.events.owned`) is the server's
own OAuth client in personal use. Rule: the app never talks to Google and never offers Google sign-in.
Hosting other people's mail on our server would change this.

Demo server gap: mock mode has no login and exists only in the demo example, refuses non-loopback
without `DEMO_MOCK_ALLOW_REMOTE=1`. For review it needs the `/api/v1` routes, a fixed demo login and a
reset; a second small Fly app, about $2-5 a month.

Distribution, open choice 8:
1. **[R] now**: TestFlight internal. No review, up to 100 team members, APNs works, builds expire after
   90 days (EAS build + submit every ~80 days). Needs the Apple Developer Program ($99 / year) and an
   Expo account for EAS builds (no Mac here).
2. **[R] later, if others should use it**: Unlisted App Distribution (full review, link only, no
   search listing), then public if wanted. Build the demo mode from day one so this stays a small step.
3. Not recommended: external TestFlight (review + demo, still 90 days), EU alternative distribution.

Owner steps before any device build: Apple Developer account, Expo account, bundle id, APNs key (.p8).

## 5. Screenshots from the cloud box

Tried in the scratchpad (not in the repo): blank Expo app, SDK 58.1.3, RN 0.88.2, react-native-web
0.21.4, Reanimated 4.7.1, worklets 0.13.0, Gesture Handler 3.3.0, node 22.

- `npm install` 11 s; `npx expo export --platform web` 10 s; `dist` 1.5 MB; no proxy trouble.
- Playwright `devices['iPhone 15 Pro']` (393x852 at 3x) rendered the list; a touch drag sent through
  CDP `Input.dispatchTouchEvent` moved a `Gesture.Pan` row (x 16 -> 151, action colour shown, spring
  back). So gesture logic is testable in CI here, mid-swipe screenshots included.
- Not on web: native tabs, liquid glass, blur, SF Symbols, UIKit headers, safe areas (0), haptics
  (no-op), SF Pro (browser font: text widths differ), iOS scroll physics. `Platform.OS` is `web`, so
  `.ios.tsx` files and iOS branches do not run.
- No `/dev/kvm`: no Android emulator in the box.

**[R]** Two tiers. (1) Design and review screenshots: web export + Playwright, with a web fallback for
tab bar and glass that copies the iOS look, a bundled SF-like font (Inter) and a fake status bar /
home-indicator frame; run against the mock server. (2) Store screenshots and real-look checks: EAS
cloud iOS simulator build + Maestro (EAS Workflows; needs the Expo account, price not checked) or a
macOS CI runner with `xcrun simctl io screenshot`. Keep screens free of `.ios.tsx` forks so tier 1
shows the same layout.

Consequence for the code layout: `mobile/` at the repo root (own `package.json`, pnpm, not in the
Cargo workspace), the API client typed from Rust structs; mock server reachable by the web export needs
CORS for one origin in demo mode only (none exists today).

## 6. Open choices (summary)

| # | Choice | Recommendation |
|---|---|---|
| 1 | Send later in v1 | no, v1.1 |
| 2 | Offline | read cache, no background sync |
| 3 | Sign-in | web auth session + one-time code -> device token |
| 4 | Push transport | direct APNs, content-free by default |
| 5 | Message frame height | WebView with only our injected measuring script |
| 6 | Swipe tiers | right Done / To do, left Snooze / Set aside; test in round 2 |
| 7 | Screener gestures | four directions + visible buttons |
| 8 | Distribution | TestFlight internal now, Unlisted later |
| 9 | UX direction | A "Today + Deck" with C's "Clear" session, Feed cards from B |
| 10 | API shape | `/api/v1` namespace (not `Accept` negotiation on old routes), versioned, documented |

## 7. Round 2 (evaluation and design)

- Prototype A on Expo web against a JSON fixture: Today, Screener deck, one list with two-tier swipes,
  Clear session, zero screen; screenshots at iPhone size; decide choices 6, 7, 9.
- Write the `/api/v1` contract (list item, stack, thread, paging cursors, errors, auth) and the two
  migrations; decide choices 3, 4, 5, 10.
- Verify the unverified: Things / Linear gesture patterns, EAS simulator + Maestro availability and
  price, native-tabs limits with long lists, WebView auto-height without script.
