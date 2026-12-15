# Mobile app screenshots (web export, mock demo)

Made by `mobile/e2e/shots.mjs` from the Expo web export served by the mock demo (`DEMO_MOCK=1`,
`DEMO_MOBILE_DIST=mobile/dist`): Chromium, iPhone 15 Pro viewport (393 x 852 at 3x), `?frame=1` (fake
status bar and home indicator, insets 47 / 34). Light unless the name ends in `-dark`. Run lines are in
the script header. v2 screens and sheets (`m3-*`, `m4-*`, `today-problems*`) come from the same demo,
paired to its real `/api/v1` (data names in `mobile/e2e/data.mjs`); `m3-*` sheets at `?fontScale=1.3`.

`mobile/e2e/flow.mjs` walks Pair -> Today -> list -> swipe Done -> Undo -> thread -> Later -> reply ->
Send -> Undo, the More screens (former `m4.mjs`), the thread actions / sheets / select (former `m3.mjs`),
then deck -> Clear -> Zero and leaving the demo. It runs in both back ends:

- `node mobile/e2e/flow.mjs http://127.0.0.1:8099/m/`: real `/api/v1` of the mock demo. It changes the
  demo's data: start a fresh demo (`DEMO_MOCK=1 DEMO_MOBILE_DIST=mobile/dist DEMO_SEND_FAILED=1
  DEMO_SYNC_PROBLEM=1`) before each run.
- `node mobile/e2e/flow.mjs http://127.0.0.1:8099/m/ --demo`: fixture back end ("Try the demo",
  `?demo=1`); a page load resets it. Clear reaches Zero by itself there, so the API step is skipped.

Step files: `steps-core.mjs`, `steps-m3.mjs`, `steps-m4.mjs`; per-back-end names and ids: `data.mjs`.

| File | Screen and state |
|---|---|
| `01-pair.png` | Pair, first screen |
| `02-pair-code.png` | Server found, code entry |
| `03-today.png`, `03-today-dark.png` | Today: Screener card, agenda, Needs you |
| `04-today-empty.png` | Today at inbox zero (`DEMO_ZERO=1`, everything done through `/api/v1`) |
| `05-list.png` | Needs answer with stack rows |
| `06-list-swipe-done.png` | Row mid-swipe right (Done), finger still down |
| `07-list-later.png` | Swipe left: the Later sheet |
| `08-shelf.png` | Shelf sheet with counts |
| `09-deck.png`, `09-deck-swipe.png` | Screener deck, card at rest and mid-swipe |
| `10-thread.png`, `10-thread-dark.png` | Thread of 12 messages, older ones folded |
| `11-thread-html.png` | Original HTML view (demo thread 6200, scrolled past its blank placeholder image) |
| `12-reply.png` | Reply sheet |
| `13-sent-undo.png` | "Sent · Undo" pill |
| `14-clear.png` | Clear session |
| `15-zero.png`, `15-zero-dark.png` | Zero screen (`DEMO_ZERO=1`) |
| `16-search.png` | Search with marked excerpts |
| `17-first-sync.png` | Today while the first sync runs (`DEMO_EMPTY=first`) |
| `today-problems.png`, `today-problems-dark.png` | Today scrolled to the Problems card (failed sends, parked Gmail label row) |
| `m3-actions.png`, `m3-actions-dark.png` | Thread actions sheet (font scale 1.3, also every `m3-*` below) |
| `m3-labels.png`, `m3-labels-dark.png` | Label picker sheet |
| `m3-remind.png`, `m3-remind-dark.png` | Remind me sheet |
| `m3-delete-in.png`, `m3-delete-in-dark.png` | Delete in… sheet |
| `m3-rule.png`, `m3-rule-dark.png` | Create rule from this mail sheet, live count |
| `m3-invite.png`, `m3-invite-dark.png` | Invite card (Accept / Maybe / Decline) on demo thread 390 |
| `m3-send.png`, `m3-send-dark.png` | Reply with the delivery options (send later) sheet |
| `m3-select.png`, `m3-select-dark.png` | List with one row selected: select bar |
| `m4-activity-light.png`, `m4-activity-dark.png` | Activity: heat map, report, rules at work |
| `m4-projects-light.png`, `m4-projects-dark.png` | Projects list |
| `m4-project-mail-light.png`, `m4-project-mail-dark.png` | One project (Acme relaunch), Mail tab |
| `m4-project-people-light.png`, `m4-project-people-dark.png` | One project, People tab |
| `m4-labels-light.png`, `m4-labels-dark.png` | Labels |
| `m4-rules-light.png`, `m4-rules-dark.png`, `m4-rules-light-1.3.png` | Rules (Smart / Senders); last one at font scale 1.3 |
| `m4-rule-editor-light.png`, `m4-rule-editor-dark.png` | Rule editor (Receipts) |
| `m4-outbox-light.png`, `m4-outbox-dark.png` | Outbox & drafts: failed, scheduled, sent but not filed |
| `m4-calendar-light.png`, `m4-calendar-dark.png` | Calendar, next 14 days |
| `m4-spam-light.png`, `m4-spam-dark.png` | Spam |
| `m4-trash-light.png`, `m4-trash-dark.png` | Trash |
| `m4-settings-light.png`, `m4-settings-dark.png`, `m4-settings-light-1.3.png` | Settings; last one at font scale 1.3 |
| `pair-qr-light.png`, `pair-qr-dark.png`, `pair-qr-expired.png` | Web `/security` "Add a phone" QR card, and the used-code state (WP-0) |
| `m4-signature-light.png`, `m4-signature-dark.png` | Signature editor for one sending address |

## What the web export cannot show

- Glass dock, haptics, native sheet detents and the iOS system UI (keyboard, share sheet, Face ID).
  The dock is a plain paper pill here. The owner checks these on TestFlight (`docs/deploy.md`).
- The HTML view uses a sandboxed iframe on the web; the phone uses a WebView, which scales a wide
  newsletter to fit. A 640 px newsletter is clipped on the right in `11-thread-html.png`.
- Push, notification taps, QR scan and the lock gate (native only).
- Shots run in Europe/Berlin (`e2e/lib.mjs` `timezoneId`); the dates in the mock data are relative to "now".
