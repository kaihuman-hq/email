# Mobile app (Expo, iOS first): pairing, Today, lists, thread, Screener deck, Clear, Zero, compose, search

## Summary

A native companion to the web client in `mobile/` (Expo SDK 58, expo-router, Reanimated, react-query). It talks to
the same server over `/api/v1`: pairing codes and Bearer device tokens (migration 041), batched actions with exact undo,
SSE, and direct APNs push. Plan: `docs/plans/mobile-plan.md`. UX decisions: `docs/plans/mobile-r2.md`.

- **Server:** `/api/v1` read routes and `POST /actions` (S1), pairing, devices and APNs (S2). The `/security` page has
  a "Phones" card. The mock demo serves the web export at `/m/`.
- **App:** Pair (code or QR), Today, lists with stacks, a stack view, the thread with an HTML original, and the
  Screener deck. It also has Clear (walk the open mail), Zero, compose with drafts, Send undo and Send later, search,
  settings, Face ID, and push.
- **Design pass ("Ink & paper", light + dark), the last change on this branch:**
  - **Look:** serif display type, a restrained ink-blue accent for unread and the active tab, and warm paper depth.
  - **Dock:** the floating dock gets a bottom inset and a scrim, so it never covers rows.
  - **Avatars:** brands show as tiles (a port of `services.rs`). People show initials on a tint from their address.
  - **Times:** "12 min" / "3 h", then a 24 h clock or the day.
  - **Thread:** reads as letters. The newest and unread messages are open; older ones fold into a paper stack.
  - **Screener deck:** cards with a hue wash, a mail preview and swipe hints.
  - **Clear:** a reading desk with a progress ring and bar.
  - **Zero:** a calm moment with a ring fill, the day count and streak dots.
- **Mobile v2 (desktop parity, `docs/plans/mobile2-plan.md`):** QR pairing (`kmail://pair`), fixes for the demo exit
  and close buttons, a thread actions sheet (label, project, mute, remind, delete in, spam, rule from mail, sender
  category, unsubscribe), invite answers, attachments, forward, send later, files, multi-select, and the screens
  Activity, Projects, Labels, Rules, Outbox & drafts (edit and resend), Calendar, Spam, Trash and Settings with
  signatures. Today lists sync problems with Retry / Drop. The server adds `/api/v1` triage and manage routes
  (`docs/workflow-api.md`, "Mobile API v2"); an RSVP mail cancelled in the outbox moves its thread back.

## Screens

Web export in the mock demo, iPhone 15 Pro viewport, Europe/Berlin (`mobile/e2e/shots.mjs`, notes in
`docs/design/mobile/README.md`).

| Screen | Light | Dark |
|---|---|---|
| Pair | [01-pair](design/mobile/01-pair.png), [02-pair-code](design/mobile/02-pair-code.png) | |
| Today | [03-today](design/mobile/03-today.png) | [03-today-dark](design/mobile/03-today-dark.png) |
| Today at zero | [04-today-empty](design/mobile/04-today-empty.png) | |
| List with stacks | [05-list](design/mobile/05-list.png) | |
| Swipe Done / Later sheet | [06-list-swipe-done](design/mobile/06-list-swipe-done.png), [07-list-later](design/mobile/07-list-later.png) | |
| Shelf | [08-shelf](design/mobile/08-shelf.png) | |
| Screener deck | [09-deck](design/mobile/09-deck.png), [09-deck-swipe](design/mobile/09-deck-swipe.png) | |
| Thread | [10-thread](design/mobile/10-thread.png) | [10-thread-dark](design/mobile/10-thread-dark.png) |
| HTML original | [11-thread-html](design/mobile/11-thread-html.png) | |
| Reply / Sent · Undo | [12-reply](design/mobile/12-reply.png), [13-sent-undo](design/mobile/13-sent-undo.png) | |
| Clear | [14-clear](design/mobile/14-clear.png) | |
| Zero | [15-zero](design/mobile/15-zero.png) | [15-zero-dark](design/mobile/15-zero-dark.png) |
| Search | [16-search](design/mobile/16-search.png) | |
| First sync | [17-first-sync](design/mobile/17-first-sync.png) | |

## Checks

- **Rust CI steps:** `fmt`, `clippy -D warnings`, `deny` (cargo-deny 0.20.2) and nextest 0.9.148 (1229 passed,
  2 skipped) all pass, as do the doc tests.
- **App checks:** `cd mobile && pnpm -s typecheck` passes, as do `node --test src/*-core.test.ts src/*/*-core.test.ts`
  (269 pass) and `npx expo export --platform web`.
- **e2e:** `mobile/e2e/flow.mjs` (core + v2 steps) passed twice on fresh mock demos in each back end: the real
  `/api/v1` (82 checks) and the fixture with `--demo` (80 checks, one justified skip). `fixtures.mjs --check` finds
  no shape problem on any live route. `shots.mjs` produced the screens above (v2 screens light + dark).
- **Install:** `pnpm install --frozen-lockfile` succeeds without lowering pnpm's `minimumReleaseAge`.

## App Store (plan section 5)

Internal TestFlight is fine now: no review, testers must be members of the App Store Connect team, and a build
expires after 90 days. A reviewed release (external TestFlight, Unlisted or public) is realistic later, with one review
round of risk:

- **Reviewer access (2.1):** use the built-in "Try the demo" mode and name it in the review notes.
- **Minimum functionality (4.2):** low risk. The app has native screens, gestures and push.
- **Privacy (5.1):** it needs a privacy policy URL and a "data not collected" label. With "Hide content" off, the push
  payload carries the sender and subject, so say so in the policy.
- **Encryption:** `ITSAppUsesNonExemptEncryption = false` is set.
- **Name and icon:** do not use "Gmail" or Google / Apple marks. "Mail" alone can be refused.
- **Account deletion:** the rule does not apply because the app creates no accounts. "Disconnect this phone" exists.

## Owner steps

1. **Accounts:** join the Apple Developer Program and create an Expo account. In App Store Connect, add a new app with
   bundle id `com.kaihuman.mail`, or a different id that you then also set in `app.json`.
2. **APNs key:** create a `.p8` key. Run `fly secrets set -a kaihuman-email APNS_KEY="$(cat AuthKey_<KEYID>.p8)"`, then
   delete the file. Set `[push] apns_key_env`, `apns_key_id`, `apns_team_id` and `apns_topic` in the config
   (`docs/security/owner-steps.md`, "Mobile").
3. **EAS placeholders:** replace them in `app.json` (`extra.eas.projectId`) and `eas.json`
   (`submit.production.ios.*`), as described in `docs/deploy.md`, "Mobile app".
4. **Build and submit:** `cd mobile && eas login && eas build -p ios --profile production && eas submit -p ios`.
5. **Install:** add yourself as an internal tester and install the app from TestFlight. Then go to `/security` on the
   web, choose "Confirm with passkey", then "Add a phone", and scan the code.
6. **Device checklist:** run the checklist in `docs/deploy.md`: glass dock, haptics, sheet detents, push, Face ID and
   QR. The web export cannot show these.

## Known gaps

- **Revoke all sessions keeps phones paired.** "Revoke all sessions" ends browser sessions only. Phones and the
  `AUTH_ENROLL` break-glass stay valid. After a suspected compromise, revoke every phone under `/security` → Phones
  by hand.
- **No brand logos.** Brand senders show monogram tiles in brand colours, because `react-native-svg` is not a
  dependency.
- **Streak dots are inferred.** The API sends only the streak and the best run, so the dots show the last streak days
  ending today. They follow the device day.
- **Clear starts at a small mark.** At the start of Clear, the ring shows a 4% start mark until the first thread is
  handled.
- **Web export limits.** The glass dock, native sheets, push, QR and the Face ID gate can only be checked on a device.
  On the web the HTML original is an iframe, so a 640 px newsletter is clipped.
- **e2e flake.** `flow.mjs` fails a step now and then, and the same run passes on retry.
- **APNs delivery** is a manual device check.
- **Web attachment taps** open `/api/v1/...` without the Bearer header: fine on the mock demo and on a device, refused
  by a real server in a browser.
- **Resent files** cannot be removed in the app (the server attaches them through `resend_of`).
- **Automatic categories:** clearing one keeps the chip selected (the server answers with the same automatic value).
- **Undo window:** `undo_seconds` is accepted but not stored (the server window is fixed).

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_01SsFUkgFCbwfw2R2X12TuxV
