# Design baseline (v13 phase 1, mock mode)

`node design-check.mjs <url> --width 390,1280 --max 20` from `web/` (see `screens.md`). No fixes in this phase.
Step rows are DOM snapshots: same score at both widths, approximate.

## G1


Mock server 127.0.0.1:8099, `node design-check.mjs <url> --width 390,1280 --max 20`.

| id | width | score line | top findings |
|---|---|---|---|
| L01 | 390 | score 58/100 — mobile 40 · a11y 100 · contrast 40 · tokens 30 · hierarchy 67 — 4 errors, 4 warnings | `touch-target a.skip`; `contrast div.screener-who > div.who > span.addr`; `contrast div.thread-row > span.meta > span.chip` |
| L01 | 1280 | score 56/100 — mobile 40 · a11y 100 · contrast 40 · tokens 28 · hierarchy 59 — 4 errors, 5 warnings | `touch-target a.skip`; `contrast div.screener-who > div.who > span.addr`; `contrast div.thread-row > span.meta > span.chip` |
| L02 | 390 | score 62/100 — mobile 40 · a11y 100 · contrast 40 · tokens 57 · hierarchy 67 — 4 errors, 4 warnings | `touch-target a.skip`; `contrast span.sender > span.sender-name > span.sep`; `contrast div.thread-row > span.meta > span.chip` |
| L02 | 1280 | score 57/100 — mobile 40 · a11y 100 · contrast 40 · tokens 37 · hierarchy 59 — 4 errors, 5 warnings | `touch-target a.skip`; `contrast span.sender > span.sender-name > span.sep`; `contrast div.thread-row > span.meta > span.chip` |
| L03 | 390 | score 67/100 — mobile 40 · a11y 100 · contrast 75 · tokens 46 · hierarchy 67 — 3 errors, 4 warnings | `touch-target a.skip`; `contrast #t-300 > div.thread-row > time`; `hierarchy/h1 — no <h1>` |
| L03 | 1280 | score 58/100 — mobile 40 · a11y 100 · contrast 50 · tokens 27 · hierarchy 59 — 3 errors, 5 warnings | `touch-target a.skip`; `contrast div.thread-row > a.line > span.snippet`; `hierarchy/h1 — no <h1>` |
| L04 | 390 | score 68/100 — mobile 40 · a11y 100 · contrast 75 · tokens 52 · hierarchy 67 — 3 errors, 4 warnings | `touch-target a.skip`; `contrast div.thread-row > span.line > span.snippet`; `hierarchy/h1 — no <h1>` |
| L04 | 1280 | score 63/100 — mobile 40 · a11y 100 · contrast 75 · tokens 30 · hierarchy 59 — 3 errors, 5 warnings | `touch-target a.skip`; `contrast div.thread-row > span.line > span.snippet`; `hierarchy/h1 — no <h1>` |
| L05 | 390 | score 62/100 — mobile 40 · a11y 100 · contrast 50 · tokens 43 · hierarchy 67 — 3 errors, 4 warnings | `touch-target a.skip`; `contrast div.thread-row > span.sender > span.sender-n`; `hierarchy/h1 — no <h1>` |
| L05 | 1280 | score 56/100 — mobile 40 · a11y 100 · contrast 40 · tokens 26 · hierarchy 59 — 3 errors, 5 warnings | `touch-target a.skip`; `contrast div.thread-row > span.sender > span.sender-n`; `hierarchy/h1 — no <h1>` |
| L06 | 390 | score 67/100 — mobile 40 · a11y 100 · contrast 75 · tokens 45 · hierarchy 67 — 3 errors, 4 warnings | `touch-target a.skip`; `contrast #t-320 > div.thread-row > time`; `hierarchy/h1 — no <h1>` |
| L06 | 1280 | score 58/100 — mobile 40 · a11y 100 · contrast 50 · tokens 27 · hierarchy 59 — 3 errors, 5 warnings | `touch-target a.skip`; `contrast div.thread-row > a.line > span.snippet`; `hierarchy/h1 — no <h1>` |
| L07 | 390 | score 62/100 — mobile 40 · a11y 100 · contrast 50 · tokens 49 · hierarchy 67 — 4 errors, 4 warnings | `touch-target a.skip`; `contrast a.line > span.subject > span.ref`; `contrast div.thread-row > span.meta > span.chip` |
| L07 | 1280 | score 57/100 — mobile 40 · a11y 100 · contrast 40 · tokens 33 · hierarchy 59 — 4 errors, 5 warnings | `touch-target a.skip`; `contrast a.line > span.subject > span.ref`; `contrast div.thread-row > span.meta > span.chip` |
| L08 | 390 | score 70/100 — mobile 40 · a11y 100 · contrast 75 · tokens 63 · hierarchy 67 — 3 errors, 4 warnings | `touch-target a.skip`; `contrast a.line > span.subject > span.ref`; `hierarchy/h1 — no <h1>` |
| L08 | 1280 | score 59/100 — mobile 40 · a11y 100 · contrast 50 · tokens 36 · hierarchy 59 — 3 errors, 5 warnings | `touch-target a.skip`; `contrast a.line > span.subject > span.ref`; `hierarchy/h1 — no <h1>` |
| L09 | 390 | score 60/100 — mobile 40 · a11y 100 · contrast 40 · tokens 47 · hierarchy 67 — 3 errors, 4 warnings | `touch-target a.skip`; `contrast div.thread-row > span.sender > span.sender-n`; `hierarchy/h1 — no <h1>` |
| L09 | 1280 | score 56/100 — mobile 40 · a11y 100 · contrast 40 · tokens 28 · hierarchy 59 — 3 errors, 5 warnings | `touch-target a.skip`; `contrast div.thread-row > span.sender > span.sender-n`; `hierarchy/h1 — no <h1>` |
| L10 | 390 | score 70/100 — mobile 40 · a11y 100 · contrast 100 · tokens 43 · hierarchy 59 — 2 errors, 5 warnings | `touch-target a.skip`; `hierarchy/h1 — no <h1>`; `token/spacing ×47` |
| L10 | 1280 | score 66/100 — mobile 40 · a11y 100 · contrast 100 · tokens 21 · hierarchy 51 — 2 errors, 6 warnings | `touch-target a.skip`; `hierarchy/h1 — no <h1>`; `token/spacing ×113` |
| L11 | 390 | score 71/100 — mobile 40 · a11y 100 · contrast 100 · tokens 39 · hierarchy 67 — 2 errors, 4 warnings | `touch-target a.skip`; `hierarchy/h1 — no <h1>`; `token/spacing ×34` |
| L11 | 1280 | score 58/100 — mobile 40 · a11y 100 · contrast 50 · tokens 26 · hierarchy 59 — 3 errors, 6 warnings | `touch-target a.skip`; `contrast nav.filters > button.fchip > kbd`; `hierarchy/h1 — no <h1>` |
| L12 | 390 | score 74/100 — mobile 40 · a11y 100 · contrast 100 · tokens 53 · hierarchy 75 — 2 errors, 3 warnings | `touch-target a.skip`; `hierarchy/h1 — no <h1>`; `token/spacing ×40` |
| L12 | 1280 | score 69/100 — mobile 40 · a11y 100 · contrast 100 · tokens 37 · hierarchy 59 — 2 errors, 5 warnings | `touch-target a.skip`; `hierarchy/h1 — no <h1>`; `token/spacing ×72` |
| L13 | 390 | score 66/100 — mobile 40 · a11y 100 · contrast 50 · tokens 67 · hierarchy 75 — 3 errors, 3 warnings | `touch-target a.skip`; `contrast span.sender > span.sender-name > span.sep`; `hierarchy/h1 — no <h1>` |
| L13 | 1280 | score 61/100 — mobile 40 · a11y 100 · contrast 50 · tokens 46 · hierarchy 59 — 3 errors, 5 warnings | `touch-target a.skip`; `contrast span.sender > span.sender-name > span.sep`; `hierarchy/h1 — no <h1>` |
| L14 | 390 | score 68/100 — mobile 40 · a11y 100 · contrast 75 · tokens 44 · hierarchy 75 — 3 errors, 3 warnings | `touch-target a.skip`; `contrast #t-322 > div.thread-row > time`; `hierarchy/h1 — no <h1>` |
| L14 | 1280 | score 59/100 — mobile 40 · a11y 100 · contrast 50 · tokens 36 · hierarchy 59 — 3 errors, 5 warnings | `touch-target a.skip`; `contrast div.thread-row > a.line > span.snippet`; `hierarchy/h1 — no <h1>` |
| L15 | 390 | score 68/100 — mobile 40 · a11y 100 · contrast 75 · tokens 47 · hierarchy 75 — 3 errors, 3 warnings | `touch-target a.skip`; `contrast #t-320 > div.thread-row > time`; `hierarchy/h1 — no <h1>` |
| L15 | 1280 | score 59/100 — mobile 40 · a11y 100 · contrast 50 · tokens 37 · hierarchy 59 — 3 errors, 5 warnings | `touch-target a.skip`; `contrast div.thread-row > a.line > span.snippet`; `hierarchy/h1 — no <h1>` |
| L16 | 390 | score 63/100 — mobile 40 · a11y 100 · contrast 50 · tokens 56 · hierarchy 67 — 3 errors, 4 warnings | `touch-target a.skip`; `contrast div.thread-row > span.meta > span.chip`; `hierarchy/h1 — no <h1>` |
| L16 | 1280 | score 62/100 — mobile 40 · a11y 100 · contrast 50 · tokens 43 · hierarchy 67 — 3 errors, 4 warnings | `touch-target a.skip`; `contrast div.thread-row > span.meta > span.chip`; `hierarchy/h1 — no <h1>` |
| L17 | 390 | score 75/100 — mobile 40 · a11y 100 · contrast 100 · tokens 60 · hierarchy 75 — 2 errors, 3 warnings | `touch-target a.skip`; `hierarchy/h1 — no <h1>`; `token/spacing ×18` |
| L17 | 1280 | score 72/100 — mobile 40 · a11y 100 · contrast 100 · tokens 44 · hierarchy 67 — 2 errors, 4 warnings | `touch-target a.skip`; `hierarchy/h1 — no <h1>`; `token/font-size ×34` |

Range: 56-75

## G2


Mock server http://127.0.0.1:8099, `node design-check.mjs`, max 20.

| id | width | score line | top findings |
|---|---|---|---|
| T01 | 390 | score 65/100 — mobile 40 · a11y 100 · contrast 40 · tokens 54 · hierarchy 92 — 3 errors, 4 warnings | touch-target a.skip; contrast span.sender > span.sender-name > span.sep; contrast div.thread-row > span.meta > span.chip |
| T01 | 1280 | score 61/100 — mobile 40 · a11y 100 · contrast 40 · tokens 35 · hierarchy 84 — 3 errors, 5 warnings | touch-target a.skip; contrast span.sender > span.sender-name > span.sep; contrast div.thread-row > span.meta > span.chip |
| T02 | 390 | score 71/100 — mobile 40 · a11y 100 · contrast 75 · tokens 49 · hierarchy 92 — 2 errors, 4 warnings | touch-target a.skip; contrast div.thread-row > span.line > span.snippet; token/spacing |
| T02 | 1280 | score 67/100 — mobile 40 · a11y 100 · contrast 75 · tokens 27 · hierarchy 84 — 2 errors, 5 warnings | touch-target a.skip; contrast div.thread-row > span.line > span.snippet; token/spacing |
| T03 | 390 | score 65/100 — mobile 40 · a11y 100 · contrast 40 · tokens 55 · hierarchy 92 — 3 errors, 4 warnings | touch-target a.skip; contrast span.sender > span.sender-name > span.sep; contrast div.thread-row > span.meta > span.chip |
| T03 | 1280 | score 61/100 — mobile 40 · a11y 100 · contrast 40 · tokens 36 · hierarchy 84 — 3 errors, 5 warnings | touch-target a.skip; contrast span.sender > span.sender-name > span.sep; contrast div.thread-row > span.meta > span.chip |
| T04 | 390 | score 62/100 — mobile 40 · a11y 100 · contrast 40 · tokens 56 · hierarchy 68 — 3 errors, 6 warnings | touch-target a.skip; contrast span.sender > span.sender-name > span.sep; contrast div.thread-row > span.meta > span.chip |
| T04 | 1280 | score 57/100 — mobile 40 · a11y 100 · contrast 40 · tokens 35 · hierarchy 60 — 3 errors, 6 warnings | touch-target a.skip; contrast span.sender > span.sender-name > span.sep; contrast div.thread-row > span.meta > span.chip |
| T05 | 390 | score 42/100 — mobile 15 · a11y 0 · contrast 100 · tokens 44 · hierarchy 75 — 14 errors, 1 warning | touch-target #q; overflow #sidebar > nav.side-section > a.container-link; axe/nested-interactive #s-dev\:example\.org > .stack-head.unread[role=… |
| T05 | 1280 | score 42/100 — mobile 15 · a11y 0 · contrast 100 · tokens 44 · hierarchy 75 — 7 errors, 1 warning | touch-target #q; overflow #sidebar > nav.side-section > a.container-link; axe/nested-interactive #s-dev\:example\.org > .stack-head.unread[role=… |
| T06 | 390 | score 55/100 — mobile 15 · a11y 40 · contrast 100 · tokens 42 · hierarchy 100 — 6 errors, 1 warning | touch-target #q; overflow #sidebar > nav.side-section > a.container-link; axe/target-size button[data-preview-toggle=""] |
| T06 | 1280 | score 55/100 — mobile 15 · a11y 40 · contrast 100 · tokens 42 · hierarchy 100 — 5 errors, 1 warning | touch-target #q; overflow #sidebar > nav.side-section > a.container-link; axe/target-size button[data-preview-toggle=""] |
| T07 | 390 | score 55/100 — mobile 15 · a11y 40 · contrast 100 · tokens 43 · hierarchy 100 — 6 errors, 1 warning | touch-target #q; overflow #sidebar > nav.side-section > a.container-link; axe/target-size button[data-preview-toggle=""] |
| T07 | 1280 | score 55/100 — mobile 15 · a11y 40 · contrast 100 · tokens 43 · hierarchy 100 — 5 errors, 1 warning | touch-target #q; overflow #sidebar > nav.side-section > a.container-link; axe/target-size button[data-preview-toggle=""] |
| T08 | 390 | score 55/100 — mobile 15 · a11y 40 · contrast 100 · tokens 43 · hierarchy 100 — 6 errors, 1 warning | touch-target #q; overflow #sidebar > nav.side-section > a.container-link; axe/target-size button[data-preview-toggle=""] |
| T08 | 1280 | score 55/100 — mobile 15 · a11y 40 · contrast 100 · tokens 43 · hierarchy 100 — 5 errors, 1 warning | touch-target #q; overflow #sidebar > nav.side-section > a.container-link; axe/target-size button[data-preview-toggle=""] |
| T09 | 390 | score 55/100 — mobile 15 · a11y 40 · contrast 100 · tokens 43 · hierarchy 100 — 6 errors, 1 warning | touch-target #q; overflow #sidebar > nav.side-section > a.container-link; axe/target-size button[data-preview-toggle=""] |
| T09 | 1280 | score 55/100 — mobile 15 · a11y 40 · contrast 100 · tokens 43 · hierarchy 100 — 5 errors, 1 warning | touch-target #q; overflow #sidebar > nav.side-section > a.container-link; axe/target-size button[data-preview-toggle=""] |
| T10 | 390 | score 54/100 — mobile 15 · a11y 40 · contrast 100 · tokens 59 · hierarchy 75 — 6 errors, 1 warning | touch-target #q; overflow #sidebar > nav.side-section > a.container-link; axe/target-size button[data-preview-toggle=""] |
| T10 | 1280 | score 54/100 — mobile 15 · a11y 40 · contrast 100 · tokens 59 · hierarchy 75 — 6 errors, 1 warning | touch-target #q; overflow #sidebar > nav.side-section > a.container-link; axe/target-size button[data-preview-toggle=""] |
| T11 | 390 | score 57/100 — mobile 15 · a11y 40 · contrast 100 · tokens 83 · hierarchy 75 — 6 errors, 1 warning | touch-target #q; overflow #sidebar > nav.side-section > a.container-link; axe/target-size button[data-preview-toggle=""] |
| T11 | 1280 | score 57/100 — mobile 15 · a11y 40 · contrast 100 · tokens 83 · hierarchy 75 — 6 errors, 1 warning | touch-target #q; overflow #sidebar > nav.side-section > a.container-link; axe/target-size button[data-preview-toggle=""] |
| T12 | 390 | score 55/100 — mobile 15 · a11y 40 · contrast 100 · tokens 43 · hierarchy 100 — 6 errors, 1 warning | touch-target #q; overflow #sidebar > nav.side-section > a.container-link; axe/target-size button[data-preview-toggle=""] |
| T12 | 1280 | score 55/100 — mobile 15 · a11y 40 · contrast 100 · tokens 43 · hierarchy 100 — 6 errors, 1 warning | touch-target #q; overflow #sidebar > nav.side-section > a.container-link; axe/target-size button[data-preview-toggle=""] |
| T13 | 390 | score 55/100 — mobile 15 · a11y 40 · contrast 100 · tokens 43 · hierarchy 100 — 6 errors, 1 warning | touch-target #q; overflow #sidebar > nav.side-section > a.container-link; axe/target-size button[data-preview-toggle=""] |
| T13 | 1280 | score 55/100 — mobile 15 · a11y 40 · contrast 100 · tokens 43 · hierarchy 100 — 6 errors, 1 warning | touch-target #q; overflow #sidebar > nav.side-section > a.container-link; axe/target-size button[data-preview-toggle=""] |
| T14 | 390 | score 55/100 — mobile 15 · a11y 40 · contrast 100 · tokens 43 · hierarchy 100 — 6 errors, 1 warning | touch-target #q; overflow #sidebar > nav.side-section > a.container-link; axe/target-size button[data-preview-toggle=""] |
| T14 | 1280 | score 55/100 — mobile 15 · a11y 40 · contrast 100 · tokens 43 · hierarchy 100 — 6 errors, 1 warning | touch-target #q; overflow #sidebar > nav.side-section > a.container-link; axe/target-size button[data-preview-toggle=""] |
| T15 | 390 | score 54/100 — mobile 15 · a11y 40 · contrast 100 · tokens 57 · hierarchy 75 — 6 errors, 1 warning | touch-target #q; overflow #sidebar > nav.side-section > a.container-link; axe/target-size button[data-preview-toggle=""] |
| T15 | 1280 | score 54/100 — mobile 15 · a11y 40 · contrast 100 · tokens 57 · hierarchy 75 — 6 errors, 1 warning | touch-target #q; overflow #sidebar > nav.side-section > a.container-link; axe/target-size button[data-preview-toggle=""] |
| T16 | 390 | score 42/100 — mobile 15 · a11y 0 · contrast 100 · tokens 44 · hierarchy 75 — 14 errors, 1 warning | touch-target #q; overflow #sidebar > nav.side-section > a.container-link; axe/label-content-name-mismatch button[data-act="pick-all"] |
| T16 | 1280 | score 42/100 — mobile 15 · a11y 0 · contrast 100 · tokens 44 · hierarchy 75 — 7 errors, 1 warning | touch-target #q; overflow #sidebar > nav.side-section > a.container-link; axe/label-content-name-mismatch button[data-act="pick-all"] |

## Steps fixed

All step strings in screens.md verified working (target element visible after the steps); none changed. Verified: T05 `aside#preview` visible, T06-T09 compose form/textarea in the pane, T10 `.palette`, T11 `dialog#help`, T12-T14 palette-style picker (input with Snooze/Label/Move placeholder), T15 `#notify-pop` display grid, T16 `#selbar` visible.
- T05 @1280: `design-check.mjs` crashes on `waitForLoadState('networkidle')` timeout after the steps (preview pane keeps the network busy; @390 passes). Measured with a throwaway copy that waits 500 ms instead (`scratchpad/g2/dc.mjs`); the tool itself is unchanged.
- T12-T14 use the generic palette markup, so their findings mostly mirror the page behind (thread 10); the open picker is a `.palette` overlay.

Range: 42-71

## G3


| id | width | score line | top findings |
|---|---|---|---|
| P01 | 390 | score 56/100 — mobile 15 · a11y 40 · contrast 100 · tokens 57 · hierarchy 92 — 11 errors, 2 warnings | `touch-target #q`; `overflow #sidebar > nav.side-section > a.container-link`; `axe/target-size button[data-preview-toggle=""]` |
| P01 | 1280 | score 56/100 — mobile 15 · a11y 40 · contrast 100 · tokens 57 · hierarchy 92 — 11 errors, 2 warnings | `touch-target #q`; `overflow #sidebar > nav.side-section > a.container-link`; `axe/target-size button[data-preview-toggle=""]` |
| P02 | 390 | score 47/100 — mobile 15 · a11y 40 · contrast 50 · tokens 58 · hierarchy 100 — 6 errors, 1 warning | `touch-target #q`; `overflow #sidebar > nav.side-section > a.container-link`; `axe/target-size button[data-preview-toggle=""]` |
| P02 | 1280 | score 47/100 — mobile 15 · a11y 40 · contrast 50 · tokens 58 · hierarchy 100 — 6 errors, 1 warning | `touch-target #q`; `overflow #sidebar > nav.side-section > a.container-link`; `axe/target-size button[data-preview-toggle=""]` |
| P03 | 390 | score 57/100 — mobile 15 · a11y 40 · contrast 100 · tokens 55 · hierarchy 100 — 7 errors, 1 warning | `touch-target #q`; `overflow #sidebar > nav.side-section > a.container-link`; `axe/target-size button[data-preview-toggle=""]` |
| P03 | 1280 | score 57/100 — mobile 15 · a11y 40 · contrast 100 · tokens 55 · hierarchy 100 — 5 errors, 1 warning | `touch-target #q`; `overflow #sidebar > nav.side-section > a.container-link`; `axe/target-size button[data-preview-toggle=""]` |
| P04 | 390 | score 58/100 — mobile 15 · a11y 40 · contrast 100 · tokens 60 · hierarchy 100 — 5 errors, 1 warning | `touch-target #q`; `overflow #sidebar > nav.side-section > a.container-link`; `axe/target-size button[data-preview-toggle=""]` |
| P04 | 1280 | score 58/100 — mobile 15 · a11y 40 · contrast 100 · tokens 60 · hierarchy 100 — 5 errors, 1 warning | `touch-target #q`; `overflow #sidebar > nav.side-section > a.container-link`; `axe/target-size button[data-preview-toggle=""]` |
| P05 | 390 | score 57/100 — mobile 15 · a11y 40 · contrast 100 · tokens 57 · hierarchy 100 — 5 errors, 1 warning | `touch-target #q`; `overflow #sidebar > nav.side-section > a.container-link`; `axe/target-size button[data-preview-toggle=""]` |
| P05 | 1280 | score 57/100 — mobile 15 · a11y 40 · contrast 100 · tokens 57 · hierarchy 100 — 5 errors, 1 warning | `touch-target #q`; `overflow #sidebar > nav.side-section > a.container-link`; `axe/target-size button[data-preview-toggle=""]` |
| P06 | 390 | score 83/100 — mobile 92 · a11y 100 · contrast 100 · tokens 27 · hierarchy 75 — 1 error, 3 warnings | `hierarchy/h1 (no h1)`; `touch-target form.login-card > button.btn`; `token/spacing ×5` |
| P06 | 1280 | score 83/100 — mobile 92 · a11y 100 · contrast 100 · tokens 27 · hierarchy 75 — 1 error, 3 warnings | `hierarchy/h1 (no h1)`; `touch-target form.login-card > button.btn`; `token/spacing ×5` |
| P07 | 390 | score 70/100 — mobile 40 · a11y 100 · contrast 100 · tokens 30 · hierarchy 67 — 2 errors, 4 warnings | `touch-target a.skip`; `hierarchy/h1 (no h1)`; `token/spacing ×15` |
| P07 | 1280 | score 68/100 — mobile 40 · a11y 100 · contrast 100 · tokens 36 · hierarchy 51 — 2 errors, 6 warnings | `touch-target a.skip`; `hierarchy/h1 (no h1)`; `token/spacing ×72` |
| P08 | 390 | score 67/100 — mobile 40 · a11y 100 · contrast 75 · tokens 48 · hierarchy 67 — 3 errors, 4 warnings | `touch-target a.skip`; `contrast #t-325 > div.thread-row > time`; `hierarchy/h1 (no h1)` |
| P08 | 1280 | score 59/100 — mobile 40 · a11y 100 · contrast 50 · tokens 29 · hierarchy 67 — 3 errors, 4 warnings | `touch-target a.skip`; `contrast div.thread-row > a.line > span.snippet`; `hierarchy/h1 (no h1)` |
| P09 | 390 | score 71/100 — mobile 40 · a11y 100 · contrast 100 · tokens 45 · hierarchy 59 — 2 errors, 5 warnings | `touch-target a.skip`; `hierarchy/h1 (no h1)`; `token/spacing ×51` |
| P09 | 1280 | score 67/100 — mobile 40 · a11y 100 · contrast 100 · tokens 21 · hierarchy 59 — 2 errors, 6 warnings | `touch-target a.skip`; `hierarchy/h1 (no h1)`; `token/spacing ×117` |
| P10 | 390 | score 59/100 — mobile 40 · a11y 100 · contrast 40 · tokens 42 · hierarchy 67 — 3 errors, 4 warnings | `touch-target a.skip`; `contrast div.thread-row > span.sender > span.sender-n`; `hierarchy/h1 (no h1)` |
| P10 | 1280 | score 57/100 — mobile 40 · a11y 100 · contrast 40 · tokens 27 · hierarchy 67 — 3 errors, 4 warnings | `touch-target a.skip`; `contrast nav.filters > button.fchip > kbd`; `hierarchy/h1 (no h1)` |
| P11 | 390 | score 62/100 — mobile 40 · a11y 100 · contrast 40 · tokens 57 · hierarchy 67 — 4 errors, 4 warnings | `touch-target a.skip`; `contrast span.sender > span.sender-name > span.sep`; `contrast div.thread-row > span.meta > span.chip` |
| P12 | 390 | score 65/100 — mobile 40 · a11y 100 · contrast 40 · tokens 54 · hierarchy 92 — 3 errors, 4 warnings | `touch-target a.skip`; `contrast span.sender > span.sender-name > span.sep`; `contrast div.thread-row > span.meta > span.chip` |
| P13 | 390 | score 55/100 — mobile 15 · a11y 40 · contrast 100 · tokens 42 · hierarchy 100 — 6 errors, 1 warning | `touch-target #q`; `overflow #sidebar > nav.side-section > a.container-link`; `axe/target-size button[data-preview-toggle=""]` |

## Steps fixed

Palette pages: Enter on the first fuzzy match does not open the page (first option is e.g. "Flag or unflag needs you"), so the entry is clicked instead. Palette prefix `PAL(x)` = `key:Control+k;type:x;ms:300;click:#palette-list [role=option]:has-text("x");ms:600`.
- P01: `PAL(Rules)`
- P02: `PAL(Rules);click:text=Sender rules;ms:600`
- P03: `PAL(Snippets)`
- P04: `PAL(Signatures)`
- P05: `PAL(Scheduled)`
- P13: `key:c;ms:600` (unchanged, verified: New message pane appears)
- Verified: sender-rules tab reaches `#sender-rules`; search hash rows P07-P09 render prompt / Results 2 / empty Results.
- Note: for `--steps` rows (P01-P05, P13) the 390 and 1280 lines are identical, the step snapshot ignores `--width`.

Range: 47-83

