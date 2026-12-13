# Mobile app screenshots (web export, mock demo)

Made by `mobile/e2e/shots.mjs` from the Expo web export served by the mock demo (`DEMO_MOCK=1`,
`DEMO_MOBILE_DIST=mobile/dist`): Chromium, iPhone 15 Pro viewport (393 x 852 at 3x), `?frame=1` (fake
status bar and home indicator, insets 47 / 34). Light unless the name ends in `-dark`. Run lines are in
the script header. `mobile/e2e/flow.mjs` walks Pair -> Today -> list -> swipe Done -> Undo -> thread ->
Later -> reply -> Send -> Undo -> deck -> Clear -> Zero on a fresh demo.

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

## What the web export cannot show

- Glass dock, haptics, native sheet detents and the iOS system UI (keyboard, share sheet, Face ID).
  The dock is a plain paper pill here. The owner checks these on TestFlight (`docs/deploy.md`).
- The HTML view uses a sandboxed iframe on the web; the phone uses a WebView, which scales a wide
  newsletter to fit. A 640 px newsletter is clipped on the right in `11-thread-html.png`.
- Push, notification taps, QR scan and the lock gate (native only).
- Shots run in Europe/Berlin (`e2e/lib.mjs` `timezoneId`); the dates in the mock data are relative to "now".
