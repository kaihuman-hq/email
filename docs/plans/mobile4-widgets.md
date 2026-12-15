# Mobile 4: iOS widgets (study + decisions)

Short study for the Expo SDK 58 app in `mobile/` (2026-12-15).

## What is useful

The app is a triage client: the user wants to know "is anything waiting for me" without opening
it, and jump straight to the right place. Widgets that answer that:

| Widget | Families | Shows | Tap |
|---|---|---|---|
| Inbox | small, medium, Lock Screen circular / rectangular / inline | Needs answer count (unread in accent), Screener senders; medium adds the top 3 "Needs you" threads | `kmail://list?view=needs-answer`, a row -> `kmail://thread/<id>`, Screener line -> `kmail://screener` |
| Today | medium, large | next agenda events of today / tomorrow, "Needs you" rows (large), zero streak footer | `kmail://today`, event -> `kmail://calendar` |
| Zero streak | small, Lock Screen circular | inbox-zero ring (open count) + streak days | `kmail://zero` |
| Compose control | Control Center / Lock Screen / Action button (iOS 18 `ControlWidget`) | "New mail" button | opens `kmail://compose` |

Rejected for now: interactive "Done" buttons in the widget (App Intents, iOS 17). They need the
Bearer token inside the extension *and* an undo path; a wrong tap on a widget has no toast. Live
Activities: nothing in mail is a timed activity. StandBy / iPad sizes come for free from the
families above (`systemLarge` is the biggest).

## Refresh budget (Apple, WidgetKit)

- A widget gets roughly 40-70 timeline reloads a day; `.after(date)` is a hint, not a promise.
  Reloads the app asks for (`WidgetCenter.reloadAllTimelines()`) while it is in the foreground do
  not count against the budget.
- So: the app writes a snapshot and reloads widgets whenever its Home data changes (start, pull,
  actions, live SSE events). The widget timeline asks for a reload every 15 min and, when the
  snapshot is older than 10 min and credentials are shared, fetches one small JSON
  (`GET /api/v1/widget?tzo=`) itself (8 s timeout, falls back to the stored snapshot).
- Lock Screen widgets render in vibrant / monochrome mode: no colors, `widgetAccentable` for the
  accent number.

## Data path

- App Group `group.com.kaihuman.mail`: `UserDefaults(suiteName:)` key `kmail.widget.snapshot` =
  snapshot JSON (no secrets), key `kmail.widget.base` = server base URL.
- Shared Keychain group `$(AppIdentifierPrefix)com.kaihuman.mail.shared`: the device Bearer token
  under account `kmail.widget.token` (written by `expo-secure-store` with `accessGroup`,
  `AFTER_FIRST_UNLOCK` so the widget can read it while the phone is locked). Demo mode writes the
  fixture snapshot and no token. "Disconnect" removes all three.
- Snapshot v1 (same shape from the app's `fromHome` and the server's `/api/v1/widget`):
  `{v:1, at, open, needs_you, needs_answer:{total,unread}, screener:{senders}, waiting:{total},
  todos:{total}, zero:{streak,best,done_today}, agenda:[{start,end,all_day,title,where?}] (<=3),
  top:[{id,from,subject,at,unread}] (<=3)}`. Times are unix seconds.

## Tooling (pins)

- `expo-widgets` 58.0.33 (first party, JSX via `@expo/ui/swift-ui`): no hooks, no imports in a
  widget body, no documented per-row deep links, no Control Center controls, and 3 days old. Not
  chosen.
- **`@bacons/apple-targets` 5.0.0** (2026-07-17, peer `expo >= 52`): real Swift / SwiftUI target in
  `mobile/targets/widget/`, linked at `expo prebuild`; App Group + keychain entitlements from
  `expo-target.config.js`; `ExtensionStorage` (App Group `UserDefaults` + `reloadWidget`) and
  `ControlWidget` support. Chosen: full WidgetKit, Lock Screen, controls, `widgetURL` / `Link`.
- Deployment target 17.0 for the widget (`containerBackground`); the control is `@available(iOS 18)`.

## Look

"Ink & paper": paper background (`bg` / `card`), ink numbers in Newsreader-like serif (system
`.serif` design in Swift, the app's Newsreader font is not bundled into the extension), the one
accent (`acc` / `mark`) for unread. Colors are the `src/theme/tokens.ts` hex values in the asset
catalog (`colors` in the target config), light + dark.

## Preview

`mobile/app/widgets-preview.tsx` (web or demo only) draws each widget and family with the RN UI
kit from a fixture snapshot, light and dark, for screenshots in the cloud box (it cannot build iOS).
