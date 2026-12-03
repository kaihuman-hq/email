# Screens (design review, mock mode)

Every reachable screen/state of the web app on mock data (v13 design pass, phase 1). Server:
`(cd web && pnpm install && pnpm build)` then `DEMO_MOCK=1 cargo run -p email-server --example demo`
(http://127.0.0.1:8099). The login page needs the normal demo: `DEMO_ADDR=127.0.0.1:8098 DEMO_TOKEN=demo cargo run -p email-server --example demo`.

## How to audit one row

From `web/`: `node design-check.mjs '<url>' [--width 390,1280] [--steps '<steps>'] [--max 20]`.

- `npx cascivo design check <url>` reaches every URL and hash route below (the app opens the hash on
  load). It has no `--width` and no pre-step, so `design-check.mjs` calls the same `check()` API
  with `width` (390 / 1280; the mobile rules always also run at 320-414).
- Keyboard/click states: `--steps` (`key:<Playwright key>`, `type:<text>`, `click:<selector>`,
  `wait:<selector>`, `ms:<n>`, `;`-separated) opens the page in Playwright, runs the steps, saves
  the DOM (scripts removed, `<base>` = the server, so CSS loads) and checks that snapshot. Caveat:
  the snapshot has no JS, so JS-only layout (e.g. computed sizes) is frozen at the step's state, and snapshot rows score the same at 390 and 1280 (a viewport-independent snapshot); treat them as approximate. Palette: `type:X;key:Enter` runs the first fuzzy match, so click the option.
- Look: `npx cascivo design see <url> --width 390` (text digest of a screenshot).
- Thread ids (seed): 10 two messages + attachment, 340 long newsletter HTML + blocked images,
  62 hostile HTML (sanitized), 330 `.ics` invite. No multi-message long thread exists in the seed.
- Not pages: exports (`/export/*`, downloads), unsubscribe (JSON / new window), agenda (needs
  Google Calendar, not seeded), AI panel (feature off in mock).

U = `http://127.0.0.1:8099`. Groups: G1 lists, G2 thread/compose + dialogs, G3 pages, search, login.
Search moved from G1 to G3 to balance the groups (17 / 16 / 13).

| id | screen / state | URL (+ steps) | group |
|---|---|---|---|
| L01 | Screener (start page, `/`) | `U/` | G1 |
| L02 | Needs answer | `U/#needs-answer` | G1 |
| L03 | Waiting | `U/#waiting` | G1 |
| L04 | Feed (stacks: github, npm, tpl) | `U/#feed` | G1 |
| L05 | Records | `U/#paper-trail` | G1 |
| L06 | Done (many items) | `U/#done` | G1 |
| L07 | Overview (4 quadrants) | `U/#overview` | G1 |
| L08 | Needs you | `U/#needs-you` | G1 |
| L09 | Label view (Work) | `U/#label?label=Work` | G1 |
| L10 | Empty state (empty label) | `U/#label?label=Newsletters` | G1 |
| L11 | Filtered empty (chips, Clear) | `U/#waiting?f=attach,unread` | G1 |
| L12 | Spam | `U/#spam` | G1 |
| L13 | Dev view | `U/#dev` | G1 |
| L14 | Set aside | `U/#set-aside` | G1 |
| L15 | Snoozed | `U/#snoozed` | G1 |
| L16 | Zen, everything but Done | `U/#zen` | G1 |
| L17 | Zen, current list (Feed) | `U/#zen-feed` | G1 |
| T01 | Thread, 2 messages + attachment | `U/threads/10` | G2 |
| T02 | Thread, long HTML + blocked-images banner | `U/threads/340` | G2 |
| T03 | Thread, hostile HTML (sanitized) | `U/threads/62` | G2 |
| T04 | Thread, `.ics` invite (RSVP block) | `U/threads/330` | G2 |
| T05 | Quick preview pane | `U/#feed` + `key:j;key:v;ms:600` | G2 |
| T06 | Compose, new | `U/#needs-answer` + `key:c;ms:600` | G2 |
| T07 | Reply | `U/threads/10` + `key:r;ms:600` | G2 |
| T08 | Reply all | `U/threads/10` + `key:a;ms:600` | G2 |
| T09 | Forward | `U/threads/10` + `key:Shift+F;ms:600` | G2 |
| T10 | Command palette | `U/` + `key:Control+k;ms:300` | G2 |
| T11 | Keyboard help dialog | `U/` + `key:?;ms:300` | G2 |
| T12 | Snooze picker | `U/threads/10` + `key:h;ms:300` | G2 |
| T13 | Label picker | `U/threads/10` + `key:l;ms:300` | G2 |
| T14 | Move picker | `U/threads/10` + `key:m;ms:300` | G2 |
| T15 | Bell popover (notifications) | `U/` + `click:[data-notify];ms:300` | G2 |
| T16 | Selection bar (all picked) | `U/#done` + `key:j;key:*;key:a;ms:300` | G2 |
| P01 | Smart rules | `U/` + `key:Control+k;type:Rules;ms:300;click:#palette-list [role=option]:has-text("Rules");ms:600` | G3 |
| P02 | Sender rules | P01 + `click:text=Sender rules;ms:600` | G3 |
| P03 | Snippets | `U/` + `key:Control+k;type:Snippets;ms:300;click:#palette-list [role=option]:has-text("Snippets");ms:600` | G3 |
| P04 | Signatures | `U/` + `key:Control+k;type:Signatures;ms:300;click:#palette-list [role=option]:has-text("Signatures");ms:600` | G3 |
| P05 | Scheduled outbox | `U/` + `key:Control+k;type:Scheduled;ms:300;click:#palette-list [role=option]:has-text("Scheduled");ms:600` | G3 |
| P06 | Login page (normal demo) | `http://127.0.0.1:8098/login` | G3 |
| P07 | Search prompt (empty query) | `U/#search` | G3 |
| P08 | Search hits | `U/#search?q=invoice` | G3 |
| P09 | Search no hits | `U/#search?q=xyzzy` | G3 |
| P10 | Search operators + chips | `U/#search?q=has:attachment` | G3 |
| P11 | Phone: inbox list (390 only) | `U/#needs-answer` | G3 |
| P12 | Phone: thread (390 only) | `U/threads/10` | G3 |
| P13 | Phone: compose (390 only) | `U/#needs-answer` + `key:c;ms:600` | G3 |

Every row is checked at 390 and 1280 (P11-P13 are the phone layout rows; they repeat L02/T01/T06 at
390 and exist so the phone layout has its own entry).
