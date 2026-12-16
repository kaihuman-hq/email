# Mobile v6 screenshots (web export, mock demo)

Glass chrome after the iOS reference: round menu button, glass pill (the screen's action), big sans
titles, calm lists without rules, a search pill over a tab bar (Today, Mail, Projects, Calendar),
graphite / white palette. 390x844 at deviceScaleFactor 2, light + dark (`-dark`). Made by
`node mobile/e2e/shots-v6.mjs <base>/m/` against a fresh `DEMO_MOCK=1 DEMO_MOBILE_DIST=mobile/dist <demo>`.

- `a-today`, `b-mail` (Needs answer), `c-feed`, `d-projects`, `e-calendar`, `f-settings`, `g-drawer`, `h-search` (dock pill = live field), `i-thread`.
- Attachments (in-app viewer): `j-att-thread` (chips), `k-att-pdf`, `l-att-md` (Markdown reading view), `m-att-image`.

Round 2: the dock pill is search again with a lime compose button; the active tab is lime on ink (brand colours of the app icon). Run headed for the PDF shot: `HEADED=1 xvfb-run -a node mobile/e2e/shots-v6.mjs <base>/m/` (headless Chromium has no PDF viewer).
