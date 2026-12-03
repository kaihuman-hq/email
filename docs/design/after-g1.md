# After G1 lists (v13 phase 2b, mock mode)

Group G1 (L01-L17, `screens.md`), each at 390 and 1280 with `node design-check.mjs <url> --width 390,1280`.
Before = after the shared fixes (`after-shared.md`), rechecked at the start of this pass. Rounds: 3 check rounds,
then one critique (`cascivo design see` at both widths, rubric in the skill) and one final check.
Skills: superpowers and caveman are not installed here; the cascivo-design skill was followed.

## Changes (CSS in `web/src/app.css`, markup in `server/src/web`)

- Phones (≤720px): the row's subject link spans the sender line too (sender on top, taps fall through), so
  every thread row has a 44px link without taller rows; stack members keep their own 44px line.
- Screener: on phones the row is subject | chip | time (was subject floating in a middle column under the time);
  the pick checkbox draws its own 16px box in a 44px hit area; at 1280 the subject is left-aligned (was centred).
- Fact pills (empty states, overview head) and the overview quad "more" button are 44px on phones; fact pills
  snap to the 4px scale (gap 8, padding 12) and show their focus ring only for keyboard focus; empty-state icon radius 16px.
- Phones: the list keeps 72px under the last row for the floating compose button; the filter chip row fades
  at the right edge (shows it scrolls); label chips in rows ellipsize instead of pushing the subject out.
- Overview quad titles and zen group titles are `<h2>` (were `<h3>` after the `<h1>`), same look.
- Filtered empty state: "Clear filters" is the primary button (the one action there).

## Scores (score before (mobile) → after (mobile a11y contrast tokens hierarchy), exit code after)

| screen | width | before → after | exit |
|---|---|---|---|
| L01 | 1280 | 78 (m40) → 93 (m100 a100 c100 t70 h84) | 0 |
| L01 | 390 | 79 (m40) → 94 (m100 a100 c100 t71 h92) | 0 |
| L02 | 1280 | 78 (m40) → 93 (m100 a100 c100 t69 h84) | 0 |
| L02 | 390 | 81 (m40) → 96 (m100 a100 c100 t80 h92) | 0 |
| L03 | 1280 | 77 (m40) → 92 (m100 a100 c100 t65 h84) | 0 |
| L03 | 390 | 80 (m40) → 95 (m100 a100 c100 t74 h92) | 0 |
| L04 | 1280 | 78 (m40) → 93 (m100 a100 c100 t66 h84) | 0 |
| L04 | 390 | 81 (m40) → 96 (m100 a100 c100 t78 h92) | 0 |
| L05 | 1280 | 77 (m40) → 92 (m100 a100 c100 t65 h84) | 0 |
| L05 | 390 | 80 (m40) → 95 (m100 a100 c100 t74 h92) | 0 |
| L06 | 1280 | 78 (m40) → 93 (m100 a100 c100 t66 h84) | 0 |
| L06 | 390 | 80 (m40) → 95 (m100 a100 c100 t73 h92) | 0 |
| L07 | 1280 | 77 (m40) → 93 (m100 a100 c100 t70 h84) | 0 |
| L07 | 390 | 79 (m40) → 95 (m100 a100 c100 t75 h92) | 0 |
| L08 | 1280 | 79 (m40) → 94 (m100 a100 c100 t73 h84) | 0 |
| L08 | 390 | 84 (m40) → 99 (m100 a100 c100 t94 h100) | 0 |
| L09 | 1280 | 80 (m50) → 93 (m100 a100 c100 t68 h84) | 0 |
| L09 | 390 | 83 (m50) → 96 (m100 a100 c100 t80 h92) | 0 |
| L10 | 1280 | 76 (m44) → 91 (m100 a100 c100 t62 h76) | 0 |
| L10 | 390 | 79 (m44) → 96 (m100 a100 c100 t86 h84) | 0 |
| L11 | 1280 | 92 (m100) → 93 (m100 a100 c100 t66 h84) | 0 |
| L11 | 390 | 95 (m100) → 95 (m100 a100 c100 t77 h92) | 0 |
| L12 | 1280 | 93 (m100) → 93 (m100 a100 c100 t70 h84) | 0 |
| L12 | 390 | 97 (m100) → 97 (m100 a100 c100 t81 h100) | 0 |
| L13 | 1280 | 79 (m40) → 94 (m100 a100 c100 t76 h84) | 0 |
| L13 | 390 | 83 (m40) → 98 (m100 a100 c100 t88 h100) | 0 |
| L14 | 1280 | 81 (m50) → 93 (m100 a100 c100 t71 h84) | 0 |
| L14 | 390 | 83 (m50) → 95 (m100 a100 c100 t67 h100) | 0 |
| L15 | 1280 | 81 (m50) → 94 (m100 a100 c100 t73 h84) | 0 |
| L15 | 390 | 84 (m50) → 96 (m100 a100 c100 t73 h100) | 0 |
| L16 | 1280 | 78 (m40) → 94 (m100 a100 c100 t67 h92) | 0 |
| L16 | 390 | 79 (m40) → 95 (m100 a100 c100 t75 h92) | 0 |
| L17 | 1280 | 76 (m40) → 91 (m100 a100 c100 t59 h84) | 0 |
| L17 | 390 | 80 (m40) → 95 (m100 a100 c100 t76 h92) | 0 |

All 34 rows: 0 errors. Range 76-97 → 91-99.

## Critique noes fixed

L01 subject centred (1280) and phone row order; L02/L07/L13 compose button over the last row; L02-L06 filter
row with no scroll cue; L07 chips squeezing the subject on phones; L10 fact pill focus ring outranking the
action; L11 weak Clear button.

## Findings left, with reason

- `token/font-size`, `hierarchy/font-sizes`, `hierarchy/body-text` (12.5px list-head subtitle): the app's
  type scale (14.5px base, 11-13px meta) is the recorded direction; needs shared type tokens on `:root`.
- `token/color` (brand avatars, label hues), `token/radius` 7px (`--r`), `token/spacing` in `#sidebar`: shared
  tokens/shell, out of G1 scope.
- Critique, not fixed: Screener bulk bar + per-row primary Allow (behaviour: bulk bar visibility); select
  chevron clipped in narrow selects (shared select style); sidebar clipped at 800px height (shell); overview
  quads use different column widths and cut the last row (needs layout work beyond a rule block); spam rows
  are one-line with heavier buttons (a row redesign); zen sender column narrow at 390 and chips far from the
  time at 1280; Label view repeats its own label chip (markup/behaviour); count in list head vs sidebar badge
  (total vs unread, copy).
