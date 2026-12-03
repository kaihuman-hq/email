# After shared fixes (v13 phase 2a, mock mode)

Shared causes fixed once in `web/src/app.css`, `web/src/zen.css`, `web/index.html` and the list-head
templates; then every screen in `screens.md` rechecked once with `node design-check.mjs <url> --width 390,1280 --max 3`.
Score cell: before → after (m mobile, a a11y, c contrast, t tokens, h hierarchy).

Tool note: `design-check.mjs` now strips `crossorigin` from step snapshots. Before, the stylesheet did
not load in a `file://` snapshot, so step rows (T05-T16, P01-P05, P13) were audited unstyled: their
`touch-target #q`, `.palette-btn`, `[data-preview-toggle]` and `overflow #sidebar a.container-link`
findings were artefacts of that, not real. Their before scores are not comparable one to one.

## Shared changes

- Skip link: a real 44px target above the viewport that slides in on focus (was a 1×1 clip).
- `--mut` 0.54 → 0.525, `--bad` 0.55 → 0.51 (light theme; dark already passed); picked rows mix muted toward `--fg2`.
- List heads (lists, search results, overview, zen, spam) are `<h1>` (same look); the list is `visibility: hidden`
  while the pane covers it (one `<h1>` per view); zen keeps its list head visually hidden instead of `display: none`.
- Shell, sidebar, buttons, selects, inputs, list head, filter chips, row gaps, screener rows, compose sheet and
  palette snapped to the 4px scale (1-2px moves; `--row` / `--row2` unchanged).
- Phones (≤720px) only: 44px `#q`, buttons, selects, inputs, filter chips and bottom-bar links.
- Select-all button: its accessible name is its visible text (title kept as the hint).
- Compose "signature" link: 24px min target.

## Ranges (before → after)

- G1 lists: 56-75 → 76-97
- G2 thread/compose/dialogs: 42-71 → 51-95
- G3 pages/search: 47-71 → 67-95

## Findings left (recurring)

- `touch-target div.thread-row > a.line` at phone widths: the subject link is one text line; the whole row is the
  touch target via JS, which the scriptless check does not see. Row-level, not changed here.
- `touch-target input.pick` (screener checkboxes), `button.fact` (overview / empty-state facts), `a.tab` (rules tabs),
  signature checkboxes: per-screen.
- `token/font-size`, `token/radius` (7px), `token/color` (brand tiles, label hues): out of this pass's scope.
- `hierarchy/body-text` (12.5px list-head subtitle) and `hierarchy/font-sizes`: type scale, out of scope.
- T11 (help dialog): `overflow #sidebar .sidebar-foot button.btn` at 320/360px and low hierarchy (dialog `h2`), screen-specific.
- P06 (login) not rechecked: needs the normal demo server.

| screen | width | before → after | findings left (top 2) |
|---|---|---|---|
| L01 | 390 | 58 → 79 (m40 a100 c100 t71 h92; 1 error, 4 warnings) | error touch-target #t-1 > div.screener-who > input.pick ×8; warn token/font-size ×18 |
| L01 | 1280 | 56 → 78 (m40 a100 c100 t70 h84; 1 error, 5 warnings) | error touch-target #t-1 > div.screener-who > input.pick ×8; warn token/font-size ×42 |
| L02 | 390 | 62 → 81 (m40 a100 c100 t79 h92; 1 error, 4 warnings) | error touch-target #t-60 > div.thread-row > a.line ×24; warn token/font-size ×29 |
| L02 | 1280 | 57 → 78 (m40 a100 c100 t69 h84; 1 error, 5 warnings) | error touch-target #t-60 > div.thread-row > a.line ×24; warn token/font-size ×91 |
| L03 | 390 | 67 → 80 (m40 a100 c100 t75 h92; 1 error, 3 warnings) | error touch-target #t-300 > div.thread-row > a.line ×6; warn token/color ×11 |
| L03 | 1280 | 58 → 77 (m40 a100 c100 t65 h84; 1 error, 5 warnings) | error touch-target #t-300 > div.thread-row > a.line ×6; warn token/font-size ×48 |
| L04 | 390 | 68 → 81 (m40 a100 c100 t78 h92; 1 error, 4 warnings) | error touch-target #t-340 > div.thread-row > a.line ×5; warn token/font-size ×11 |
| L04 | 1280 | 63 → 78 (m40 a100 c100 t66 h84; 1 error, 5 warnings) | error touch-target #t-340 > div.thread-row > a.line ×5; warn token/font-size ×52 |
| L05 | 390 | 62 → 80 (m40 a100 c100 t75 h92; 1 error, 3 warnings) | error touch-target #t-40 > div.thread-row > a.line ×4; warn token/font-size ×9 |
| L05 | 1280 | 56 → 77 (m40 a100 c100 t65 h84; 1 error, 5 warnings) | error touch-target #t-40 > div.thread-row > a.line ×4; warn token/font-size ×46 |
| L06 | 390 | 67 → 80 (m40 a100 c100 t74 h92; 1 error, 3 warnings) | error touch-target #t-320 > div.thread-row > a.line ×7; warn token/color ×12 |
| L06 | 1280 | 58 → 78 (m40 a100 c100 t66 h84; 1 error, 5 warnings) | error touch-target #t-320 > div.thread-row > a.line ×7; warn token/font-size ×52 |
| L07 | 390 | 62 → 79 (m40 a100 c100 t75 h84; 1 error, 5 warnings) | error touch-target header.list-head > span.ov-tools > button.fact ×68; warn token/color ×82 |
| L07 | 1280 | 57 → 77 (m40 a100 c100 t69 h76; 1 error, 6 warnings) | error touch-target header.list-head > span.ov-tools > button.fact ×68; warn token/font-size ×168 |
| L08 | 390 | 70 → 84 (m40 a100 c100 t95 h100; 1 error, 2 warnings) | error touch-target #t-60 > div.thread-row > a.line ×5; warn token/font-size ×3 |
| L08 | 1280 | 59 → 79 (m40 a100 c100 t73 h84; 1 error, 5 warnings) | error touch-target #t-60 > div.thread-row > a.line ×5; warn token/font-size ×41 |
| L09 | 390 | 60 → 83 (m50 a100 c100 t81 h92; 1 error, 4 warnings) | error touch-target #t-10 > div.thread-row > a.line ×2; warn token/font-size ×6 |
| L09 | 1280 | 56 → 80 (m50 a100 c100 t68 h84; 1 error, 5 warnings) | error touch-target #t-10 > div.thread-row > a.line ×2; warn token/font-size ×41 |
| L10 | 390 | 70 → 79 (m44 a100 c100 t70 h84; 0 errors, 6 warnings) | warn touch-target div.empty > div.empty-facts > button.fact ×7; warn token/spacing ×17 |
| L10 | 1280 | 66 → 76 (m44 a100 c100 t56 h76; 0 errors, 7 warnings) | warn touch-target div.empty > div.empty-facts > button.fact ×7; warn token/font-size ×53 |
| L11 | 390 | 71 → 95 (m100 a100 c100 t74 h92; 0 errors, 4 warnings) | warn token/font-size ×6; warn token/spacing ×2 |
| L11 | 1280 | 58 → 92 (m100 a100 c100 t65 h84; 0 errors, 6 warnings) | warn token/font-size ×41; warn token/color ×9 |
| L12 | 390 | 74 → 97 (m100 a100 c100 t82 h100; 0 errors, 2 warnings) | warn token/font-size ×8; warn token/color ×7 |
| L12 | 1280 | 69 → 93 (m100 a100 c100 t70 h84; 0 errors, 5 warnings) | warn token/font-size ×33; warn token/color ×16 |
| L13 | 390 | 66 → 83 (m40 a100 c100 t88 h100; 1 error, 3 warnings) | error touch-target #t-60 > div.thread-row > a.line ×11; warn token/font-size ×11 |
| L13 | 1280 | 61 → 79 (m40 a100 c100 t76 h84; 1 error, 5 warnings) | error touch-target #t-60 > div.thread-row > a.line ×11; warn token/font-size ×47 |
| L14 | 390 | 68 → 83 (m50 a100 c100 t69 h100; 1 error, 2 warnings) | error touch-target #t-322 > div.thread-row > a.line ×2; warn token/font-size ×5 |
| L14 | 1280 | 59 → 81 (m50 a100 c100 t71 h84; 1 error, 5 warnings) | error touch-target #t-322 > div.thread-row > a.line ×2; warn token/font-size ×26 |
| L15 | 390 | 68 → 84 (m50 a100 c100 t74 h100; 1 error, 2 warnings) | error touch-target #t-320 > div.thread-row > a.line ×2; warn token/font-size ×5 |
| L15 | 1280 | 59 → 81 (m50 a100 c100 t73 h84; 1 error, 5 warnings) | error touch-target #t-320 > div.thread-row > a.line ×2; warn token/font-size ×26 |
| L16 | 390 | 63 → 79 (m40 a100 c100 t75 h84; 1 error, 5 warnings) | error touch-target div.thread-row > a.line ×73 |
| L16 | 1280 | 62 → 78 (m40 a100 c100 t67 h84; 1 error, 5 warnings) | error touch-target div.thread-row > a.line ×73 |
| L17 | 390 | 75 → 80 (m40 a100 c100 t76 h92; 1 error, 4 warnings) | error touch-target div.thread-row > a.line ×5 |
| L17 | 1280 | 72 → 76 (m40 a100 c100 t59 h84; 1 error, 5 warnings) | error touch-target div.thread-row > a.line ×5 |
| T01 | 390 | 65 → 95 (m100 a100 c100 t73 h92; 0 errors, 4 warnings) | warn token/spacing  ×8; warn token/font-size  ×7 |
| T01 | 1280 | 61 → 93 (m100 a100 c100 t64 h92; 0 errors, 4 warnings) | warn token/font-size  ×44; warn token/spacing  ×16 |
| T02 | 390 | 71 → 95 (m100 a100 c100 t72 h92; 0 errors, 4 warnings) | warn token/spacing  ×7; warn token/font-size  ×6 |
| T02 | 1280 | 67 → 93 (m100 a100 c100 t63 h92; 0 errors, 4 warnings) | warn token/font-size  ×42; warn token/spacing  ×15 |
| T03 | 390 | 65 → 95 (m100 a100 c100 t76 h92; 0 errors, 3 warnings) | warn token/spacing  ×7; warn token/font-size  ×6 |
| T03 | 1280 | 61 → 93 (m100 a100 c100 t64 h92; 0 errors, 4 warnings) | warn token/font-size  ×42; warn token/spacing  ×15 |
| T04 | 390 | 62 → 92 (m100 a100 c100 t81 h68; 0 errors, 6 warnings) | warn token/spacing  ×7; warn token/font-size  ×5 |
| T04 | 1280 | 57 → 90 (m100 a100 c100 t64 h68; 0 errors, 6 warnings) | warn token/font-size  ×45; warn token/spacing  ×15 |
| T05 | 390 | 42 → 72 (m40 a100 c100 t23 h92; 1 error, 5 warnings) | error touch-target #t-340 > div.thread-row > a.line ×5; warn token/color  ×27 |
| T05 | 1280 | 42 → 69 (m40 a100 c100 t10 h84; 1 error, 6 warnings) | error touch-target #t-340 > div.thread-row > a.line ×5; warn token/font-size  ×98 |
| T06 | 390 | 55 → 77 (m60 a100 c100 t29 h84; 0 errors, 6 warnings) | warn touch-target div.sheet > div.from-hint > a.muted ×5; warn token/radius  ×12 |
| T06 | 1280 | 55 → 74 (m60 a100 c100 t12 h84; 0 errors, 7 warnings) | warn touch-target div.sheet > div.from-hint > a.muted ×5; warn token/font-size  ×49 |
| T07 | 390 | 55 → 69 (m40 a100 c100 t22 h68; 0 errors, 7 warnings) | warn touch-target fieldset.seg > label.seg-opt > input ×11; warn token/spacing  ×27 |
| T07 | 1280 | 55 → 65 (m40 a100 c100 t7 h60; 0 errors, 8 warnings) | warn touch-target fieldset.seg > label.seg-opt > input ×11; warn token/font-size  ×63 |
| T08 | 390 | 55 → 69 (m40 a100 c100 t22 h68; 0 errors, 7 warnings) | warn touch-target fieldset.seg > label.seg-opt > input ×11; warn token/spacing  ×27 |
| T08 | 1280 | 55 → 65 (m40 a100 c100 t7 h60; 0 errors, 8 warnings) | warn touch-target fieldset.seg > label.seg-opt > input ×11; warn token/font-size  ×63 |
| T09 | 390 | 55 → 67 (m40 a100 c100 t18 h60; 0 errors, 7 warnings) | warn touch-target fieldset.seg > label.seg-opt > input ×9; warn token/spacing  ×25 |
| T09 | 1280 | 55 → 64 (m40 a100 c100 t7 h52; 0 errors, 8 warnings) | warn touch-target fieldset.seg > label.seg-opt > input ×9; warn token/font-size  ×60 |
| T10 | 390 | 54 → 74 (m40 a100 c100 t32 h92; 1 error, 5 warnings) | error touch-target #t-1 > div.screener-who > input.pick ×8; warn token/radius  ×100 |
| T10 | 1280 | 54 → 69 (m40 a100 c100 t6 h84; 1 error, 6 warnings) | error touch-target #t-1 > div.screener-who > input.pick ×8; warn token/font-size  ×193 |
| T11 | 390 | 57 → 54 (m0 a100 c100 t29 h32; 2 errors, 6 warnings) | error touch-target #t-1 > div.screener-who > input.pick ×8; error overflow #sidebar > div.sidebar-foot > button.btn ×3 |
| T11 | 1280 | 57 → 51 (m0 a100 c100 t10 h32; 2 errors, 6 warnings) | error touch-target #t-1 > div.screener-who > input.pick ×8; error overflow #sidebar > div.sidebar-foot > button.btn ×3 |
| T12 | 390 | 55 → 87 (m100 a100 c100 t24 h92; 0 errors, 5 warnings) | warn token/radius  ×27; warn token/font-size  ×16 |
| T12 | 1280 | 55 → 85 (m100 a100 c100 t9 h92; 0 errors, 5 warnings) | warn token/font-size  ×78; warn token/radius  ×48 |
| T13 | 390 | 55 → 87 (m100 a100 c100 t24 h92; 0 errors, 5 warnings) | warn token/radius  ×32; warn token/spacing  ×15 |
| T13 | 1280 | 55 → 85 (m100 a100 c100 t8 h92; 0 errors, 5 warnings) | warn token/font-size  ×80; warn token/radius  ×53 |
| T14 | 390 | 55 → 88 (m100 a100 c100 t26 h92; 0 errors, 5 warnings) | warn token/radius  ×29; warn token/spacing  ×21 |
| T14 | 1280 | 55 → 85 (m100 a100 c100 t11 h92; 0 errors, 5 warnings) | warn token/font-size  ×83; warn token/radius  ×50 |
| T15 | 390 | 54 → 70 (m40 a100 c100 t8 h92; 1 error, 5 warnings) | error touch-target #t-1 > div.screener-who > input.pick ×8; warn token/radius  ×30 |
| T15 | 1280 | 54 → 68 (m40 a100 c100 t3 h84; 1 error, 6 warnings) | error touch-target #t-1 > div.screener-who > input.pick ×8; warn token/font-size  ×74 |
| T16 | 390 | 42 → 70 (m40 a100 c100 t9 h92; 1 error, 5 warnings) | error touch-target div.thread-row > a.line ×20 |
| T16 | 1280 | 42 → 68 (m40 a100 c100 t0 h84; 1 error, 6 warnings) | error touch-target div.thread-row > a.line ×20 |
| P01 | 390 | 56 → 83 (m92 a100 c100 t23 h76; 0 errors, 8 warnings) | touch-target #smart-rules > nav.tabs > a.tab ×1; token/radius 7px ×23 |
| P01 | 1280 | 56 → 80 (m92 a100 c100 t2 h76; 0 errors, 8 warnings) | touch-target #smart-rules > nav.tabs > a.tab ×1; token/font-size ×68 |
| P02 | 390 | 47 → 70 (m40 a100 c100 t17 h84; 1 error, 6 warnings) | ERR touch-target #rules > nav.tabs > a.tab ×9; token/spacing ×51 |
| P02 | 1280 | 47 → 68 (m40 a100 c100 t0 h84; 1 error, 6 warnings) | ERR touch-target #rules > nav.tabs > a.tab ×9; token/font-size ×72 |
| P03 | 390 | 57 → 86 (m92 a100 c100 t27 h92; 0 errors, 5 warnings) | touch-target #snippets > form.snip-form > input ×1; token/radius ×17 |
| P03 | 1280 | 57 → 81 (m92 a100 c100 t4 h84; 0 errors, 7 warnings) | touch-target #snippets > form.snip-form > input ×1; token/font-size ×58 |
| P04 | 390 | 58 → 73 (m40 a100 c100 t28 h92; 1 error, 4 warnings) | ERR touch-target div.sig-opts > label:nth-of-type(1) > input ×4; token/spacing ×14 |
| P04 | 1280 | 58 → 67 (m40 a100 c100 t6 h76; 1 error, 7 warnings) | ERR touch-target div.sig-opts > label:nth-of-type(1) > input ×4; token/font-size ×58 |
| P05 | 390 | 57 → 87 (m100 a100 c100 t23 h92; 0 errors, 4 warnings) | token/radius ×14; token/spacing ×7 |
| P05 | 1280 | 57 → 84 (m100 a100 c100 t6 h84; 0 errors, 6 warnings) | token/font-size ×52; token/radius ×32 |
| P06 | 390 | 83 → not rechecked | — |
| P06 | 1280 | 83 → not rechecked | — |
| P07 | 390 | 70 → 92 (m100 a100 c100 t57 h92; 0 errors, 4 warnings) | token/font-size ×4; token/spacing ×2 |
| P07 | 1280 | 68 → 92 (m100 a100 c100 t71 h76; 0 errors, 6 warnings) | token/font-size ×23; token/color ×9 |
| P08 | 390 | 67 → 83 (m50 a100 c100 t77 h92; 1 error, 4 warnings) | ERR touch-target #t-325 > div.thread-row > a.line ×2; token/font-size ×6 |
| P08 | 1280 | 59 → 81 (m50 a100 c100 t65 h92; 1 error, 4 warnings) | ERR touch-target #t-325 > div.thread-row > a.line ×2; token/font-size ×40 |
| P09 | 390 | 71 → 79 (m44 a100 c100 t69 h84; 0 errors, 6 warnings) | touch-target div.empty > div.empty-facts > button.fact ×7; token/spacing ×23 |
| P09 | 1280 | 67 → 77 (m44 a100 c100 t53 h84; 0 errors, 7 warnings) | touch-target div.empty > div.empty-facts > button.fact ×7; token/font-size ×51 |
| P10 | 390 | 59 → 79 (m40 a100 c100 t71 h92; 1 error, 4 warnings) | ERR touch-target #t-10 > div.thread-row > a.line ×5; token/font-size ×12 |
| P10 | 1280 | 57 → 78 (m40 a100 c100 t63 h92; 1 error, 4 warnings) | ERR touch-target #t-10 > div.thread-row > a.line ×5; token/font-size ×51 |
| P11 | 390 | 62 → 81 (m40 a100 c100 t79 h92; 1 error, 4 warnings) | ERR touch-target #t-60 > div.thread-row > a.line ×24; token/font-size ×29 |
| P12 | 390 | 65 → 95 (m100 a100 c100 t73 h92; 0 errors, 4 warnings) | token/spacing ×8; token/font-size ×7 |
| P13 | 390 | 55 → 77 (m60 a100 c100 t29 h84; 0 errors, 6 warnings) | touch-target div.sheet > div.from-hint > a.muted ×5; token/radius ×12 |
