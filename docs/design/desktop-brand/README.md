# Desktop brand screenshots (mock demo)

The desktop web app after the brand pass (graphite + lime; kaihuman-hq/brand `desktop/`), light and dark,
1440x900 at 2x (phone 390x844 at 3x). Made by `node web/e2e/brand-shots.mjs [base] [zeroBase]` against a
fresh mock demo (`DEMO_MOCK=1`) and, for `zero`, a second one with `DEMO_EMPTY=1` on :8097.

| Screen | Light | Dark | Brand mockup |
|---|---|---|---|
| Inbox list (Needs answer, comfortable rows, open stack head) | [inbox-light](inbox-light.png) | [inbox-dark](inbox-dark.png) | `desktop/mockups/inbox.html` |
| Cursor row + hover actions | [cursor-hover-light](cursor-hover-light.png) | [cursor-hover-dark](cursor-hover-dark.png) | `inbox.html` (rows) |
| Stack open (members) | [stack-open-light](stack-open-light.png) | [stack-open-dark](stack-open-dark.png) | `inbox.html` (stack) |
| Reader sheet + reply dock | [reader-light](reader-light.png) | [reader-dark](reader-dark.png) | `inbox.html` (reader) |
| Inline reply (Send = the lime CTA) | [inline-reply-light](inline-reply-light.png) | [inline-reply-dark](inline-reply-dark.png) | `compose.html` (reply card) |
| Compose | [compose-light](compose-light.png) | [compose-dark](compose-dark.png) | `compose.html` |
| Command palette | [palette-light](palette-light.png) | [palette-dark](palette-dark.png) | `palette.html` |
| Settings | [settings-light](settings-light.png) | [settings-dark](settings-dark.png) | `settings.html` |
| Home | [home-light](home-light.png) | [home-dark](home-dark.png) | (no mockup) |
| Overview (Feed tab) | [overview-light](overview-light.png) | [overview-dark](overview-dark.png) | (no mockup) |
| Overview (Records tab) | [overview-records-light](overview-records-light.png) | [overview-records-dark](overview-records-dark.png) | (no mockup) |
| Today | [today-light](today-light.png) | [today-dark](today-dark.png) | `zero.html` (Today card) |
| Inbox zero | [zero-light](zero-light.png) | [zero-dark](zero-dark.png) | `zero.html` |
| Calendar (week) | [calendar-light](calendar-light.png) | [calendar-dark](calendar-dark.png) | (no mockup) |
| Phone list | [phone-list-light](phone-list-light.png) | [phone-list-dark](phone-list-dark.png) | mobile app (`mobile/`) |

Lime appears only on the one call to action per surface (Compose, Reply, Send, confirms, New event) and the
unread dots; every other primary button (Save, Create, Allow, ...) is the neutral ink pill.
