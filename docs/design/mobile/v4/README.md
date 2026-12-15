# Mobile v4 screenshots (web export, mock demo)

390x844 at deviceScaleFactor 2, light + dark (`-dark`). Made by `node mobile/e2e/shots-v4.mjs <base>/m/` against `DEMO_MOCK=1 DEMO_MOBILE_DIST=mobile/dist <demo>`.

- `a-today.png`: Today with the top action space (More) and the dock (Mail toggle, search field, compose).
- `b-today-scrolled.png`: Today scrolled, top action space gone, paper band over the status bar.
- `c-mail.png`: Mail list, icon-only view strip with the labelled active pill, Select top right.
- `d-mail-scrolled.png`: Mail scrolled, top space gone, strip pinned under the status bar.
- `e-more.png`: More menu from the top action space (Settings last).
- `f-select.png`: Select mode from the top Select button, 2 rows picked, bulk bar.
- `g-search.png`: a tap on the dock search field opens Search; "invoice" typed, results highlighted.
- `h-thread.png`: thread detail with back / Delete / More actions at the top.
- `i-thread-scrolled.png`: the same thread with earlier messages shown, scrolled, actions gone.
- `w-widgets-light.png`, `w-widgets-dark.png`: widgets preview (`/m/widgets-preview`), every family.
- `w-widgets-empty-light.png`, `w-widgets-empty-dark.png`: the same with `?empty=1` (inbox zero).
