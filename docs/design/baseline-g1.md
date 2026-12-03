# Baseline G1 (lists, L01-L17)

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
