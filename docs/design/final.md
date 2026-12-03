# Final recheck (v13 phase 3, mock mode)

All 46 rows of `screens.md` (L01-L17, T01-T16, P01-P13) were checked at 390 and 1280. P11-P13 are phone-only, so they were checked at 390 only.
The command was `node design-check.mjs <url> --width 390,1280 --max 20 [--steps …]`, run on mock data after the phase 3 fixes.
Baseline = the score in `baseline.md` (phase 1, before any fix). Columns: mobile, a11y, contrast, tokens, hierarchy; exit = error count (0 = no errors).
Skills: superpowers and caveman are not installed here. The cascivo-design skill was followed, and a separate agent did the visual recheck.

## Changes in this phase

- Key-hint bar: hints and the "Mock data" badge keep their width (`flex: none`), so kbd chips no longer squeeze into
  their words at 721-1000px. When the bar is narrow, the least used hints (move, undo, then label, filter) are hidden. They
  are still listed under `?`. This is a container query on `#hints`.
- Sidebar (>720px): only the Labels list scrolls, so Compose, Spam, Rules and Theme stay visible at 800px window height.
- Selects: the arrow is a single centred wedge (`conic-gradient`, `right 9px center`). It replaces two 4px halves that split
  at fractional sizes (UI zoom 1.04) and sat 13px from the top (off-centre in the 44px phone selects). The overrides in compose, rules and send-later follow it.
- Type tokens on `:root`: `--fs-9_5` … `--fs-20` (9.5, 10, 10.5, 11, 11.5, 12.5, 13, 13.5, 15, 17, 18, 20px) plus the
  existing `--fs` 14.5px. Every `font`/`font-size` literal in `web/src/*.css` now uses them. Rendered sizes are unchanged and no size was changed for hierarchy.
  `radius: 7px` literals use `--r`. The reply "…" pill radius changed from 5px to 4px (on scale).
- Phone selection bar (≤720px): buttons are 44×44 (were 31×28).
- Phone list rows without chips (found by the visual recheck at 390px on `#done`): the subject link spans both grid rows,
  so line 2 collapsed and the subject was drawn over the sender. Line 2 now has a 20px minimum (`grid-template-rows`).
- Page subtitles (`.pane-title p`): `max-inline-size: 65ch` (Snippets, Signatures ran 83-105ch at 1280).
- `design-check.mjs` (dev tool) inlines same-origin stylesheets into step snapshots. Before this, a file:// snapshot
  could not read cross-origin `cssRules`, so `:root` tokens were invisible and every step row scored tokens near 0.
  Part of the token gain on step rows (T05-T16, P01-P05, P13) comes from this measurement fix.

## Scores

| id | width | baseline → final | mobile | a11y | contrast | tokens | hierarchy | exit |
|---|---|---|---|---|---|---|---|---|
| L01 | 390 | 58 → 98 | 100 | 100 | 100 | 93 | 92 | 0 |
| L01 | 1280 | 56 → 97 | 100 | 100 | 100 | 94 | 84 | 0 |
| L02 | 390 | 62 → 97 | 100 | 100 | 100 | 89 | 92 | 0 |
| L02 | 1280 | 57 → 96 | 100 | 100 | 100 | 90 | 84 | 0 |
| L03 | 390 | 67 → 97 | 100 | 100 | 100 | 88 | 92 | 0 |
| L03 | 1280 | 58 → 96 | 100 | 100 | 100 | 92 | 84 | 0 |
| L04 | 390 | 68 → 97 | 100 | 100 | 100 | 91 | 92 | 0 |
| L04 | 1280 | 63 → 97 | 100 | 100 | 100 | 93 | 84 | 0 |
| L05 | 390 | 62 → 97 | 100 | 100 | 100 | 90 | 92 | 0 |
| L05 | 1280 | 56 → 97 | 100 | 100 | 100 | 93 | 84 | 0 |
| L06 | 390 | 67 → 97 | 100 | 100 | 100 | 89 | 92 | 0 |
| L06 | 1280 | 58 → 97 | 100 | 100 | 100 | 93 | 84 | 0 |
| L07 | 390 | 62 → 97 | 100 | 100 | 100 | 86 | 92 | 0 |
| L07 | 1280 | 57 → 96 | 100 | 100 | 100 | 91 | 84 | 0 |
| L08 | 390 | 70 → 100 | 100 | 100 | 100 | 98 | 100 | 0 |
| L08 | 1280 | 59 → 97 | 100 | 100 | 100 | 96 | 84 | 0 |
| L09 | 390 | 60 → 98 | 100 | 100 | 100 | 94 | 92 | 0 |
| L09 | 1280 | 56 → 97 | 100 | 100 | 100 | 95 | 84 | 0 |
| L10 | 390 | 70 → 97 | 100 | 100 | 100 | 98 | 84 | 0 |
| L10 | 1280 | 66 → 96 | 100 | 100 | 100 | 95 | 76 | 0 |
| L11 | 390 | 71 → 98 | 100 | 100 | 100 | 97 | 92 | 0 |
| L11 | 1280 | 58 → 97 | 100 | 100 | 100 | 95 | 84 | 0 |
| L12 | 390 | 74 → 99 | 100 | 100 | 100 | 92 | 100 | 0 |
| L12 | 1280 | 69 → 97 | 100 | 100 | 100 | 93 | 84 | 0 |
| L13 | 390 | 66 → 99 | 100 | 100 | 100 | 95 | 100 | 0 |
| L13 | 1280 | 61 → 97 | 100 | 100 | 100 | 94 | 84 | 0 |
| L14 | 390 | 68 → 98 | 100 | 100 | 100 | 89 | 100 | 0 |
| L14 | 1280 | 59 → 97 | 100 | 100 | 100 | 93 | 84 | 0 |
| L15 | 390 | 68 → 99 | 100 | 100 | 100 | 92 | 100 | 0 |
| L15 | 1280 | 59 → 97 | 100 | 100 | 100 | 94 | 84 | 0 |
| L16 | 390 | 63 → 97 | 100 | 100 | 100 | 86 | 92 | 0 |
| L16 | 1280 | 62 → 97 | 100 | 100 | 100 | 89 | 92 | 0 |
| L17 | 390 | 75 → 97 | 100 | 100 | 100 | 87 | 92 | 0 |
| L17 | 1280 | 72 → 96 | 100 | 100 | 100 | 90 | 84 | 0 |
| T01 | 390 | 65 → 98 | 100 | 100 | 100 | 94 | 92 | 0 |
| T01 | 1280 | 61 → 98 | 100 | 100 | 100 | 95 | 92 | 0 |
| T02 | 390 | 71 → 98 | 100 | 100 | 100 | 96 | 92 | 0 |
| T02 | 1280 | 67 → 98 | 100 | 100 | 100 | 95 | 92 | 0 |
| T03 | 390 | 65 → 98 | 100 | 100 | 100 | 96 | 92 | 0 |
| T03 | 1280 | 61 → 98 | 100 | 100 | 100 | 95 | 92 | 0 |
| T04 | 390 | 62 → 97 | 100 | 100 | 100 | 99 | 84 | 0 |
| T04 | 1280 | 57 → 97 | 100 | 100 | 100 | 96 | 84 | 0 |
| T05 | 390 | 42 → 97 | 100 | 100 | 100 | 91 | 92 | 0 |
| T05 | 1280 | 42 → 96 | 100 | 100 | 100 | 92 | 84 | 0 |
| T06 | 390 | 55 → 97 | 100 | 100 | 100 | 94 | 84 | 0 |
| T06 | 1280 | 55 → 97 | 100 | 100 | 100 | 93 | 84 | 0 |
| T07 | 390 | 55 → 94 | 100 | 100 | 100 | 93 | 68 | 0 |
| T07 | 1280 | 55 → 94 | 100 | 100 | 100 | 93 | 68 | 0 |
| T08 | 390 | 55 → 94 | 100 | 100 | 100 | 93 | 68 | 0 |
| T08 | 1280 | 55 → 94 | 100 | 100 | 100 | 93 | 68 | 0 |
| T09 | 390 | 55 → 93 | 100 | 100 | 100 | 93 | 60 | 0 |
| T09 | 1280 | 55 → 93 | 100 | 100 | 100 | 93 | 60 | 0 |
| T10 | 390 | 54 → 98 | 100 | 100 | 100 | 97 | 92 | 0 |
| T10 | 1280 | 54 → 97 | 100 | 100 | 100 | 97 | 84 | 0 |
| T11 | 390 | 57 → 99 | 100 | 100 | 100 | 99 | 92 | 0 |
| T11 | 1280 | 57 → 97 | 100 | 100 | 100 | 98 | 84 | 0 |
| T12 | 390 | 55 → 98 | 100 | 100 | 100 | 96 | 92 | 0 |
| T12 | 1280 | 55 → 98 | 100 | 100 | 100 | 94 | 92 | 0 |
| T13 | 390 | 55 → 98 | 100 | 100 | 100 | 96 | 92 | 0 |
| T13 | 1280 | 55 → 98 | 100 | 100 | 100 | 94 | 92 | 0 |
| T14 | 390 | 55 → 98 | 100 | 100 | 100 | 96 | 92 | 0 |
| T14 | 1280 | 55 → 98 | 100 | 100 | 100 | 95 | 92 | 0 |
| T15 | 390 | 54 → 98 | 100 | 100 | 100 | 93 | 92 | 0 |
| T15 | 1280 | 54 → 97 | 100 | 100 | 100 | 94 | 84 | 0 |
| T16 | 390 | 42 → 96 | 100 | 100 | 100 | 83 | 92 | 0 |
| T16 | 1280 | 42 → 95 | 100 | 100 | 100 | 85 | 84 | 0 |
| P01 | 390 | 56 → 96 | 100 | 100 | 100 | 90 | 84 | 0 |
| P01 | 1280 | 56 → 96 | 100 | 100 | 100 | 90 | 84 | 0 |
| P02 | 390 | 47 → 97 | 100 | 100 | 100 | 99 | 84 | 0 |
| P02 | 1280 | 47 → 97 | 100 | 100 | 100 | 96 | 84 | 0 |
| P03 | 390 | 57 → 98 | 100 | 100 | 100 | 95 | 92 | 0 |
| P03 | 1280 | 57 → 97 | 100 | 100 | 100 | 93 | 84 | 0 |
| P04 | 390 | 58 → 97 | 100 | 100 | 100 | 91 | 92 | 0 |
| P04 | 1280 | 58 → 97 | 100 | 100 | 100 | 93 | 84 | 0 |
| P05 | 390 | 57 → 98 | 100 | 100 | 100 | 97 | 92 | 0 |
| P05 | 1280 | 57 → 97 | 100 | 100 | 100 | 94 | 84 | 0 |
| P06 | 390 | 83 → 97 | 100 | 100 | 100 | 83 | 100 | 0 |
| P06 | 1280 | 83 → 97 | 100 | 100 | 100 | 83 | 100 | 0 |
| P07 | 390 | 70 → 98 | 100 | 100 | 100 | 94 | 92 | 0 |
| P07 | 1280 | 68 → 96 | 100 | 100 | 100 | 94 | 76 | 0 |
| P08 | 390 | 67 → 98 | 100 | 100 | 100 | 94 | 92 | 0 |
| P08 | 1280 | 59 → 98 | 100 | 100 | 100 | 93 | 92 | 0 |
| P09 | 390 | 71 → 97 | 100 | 100 | 100 | 96 | 84 | 0 |
| P09 | 1280 | 67 → 97 | 100 | 100 | 100 | 94 | 84 | 0 |
| P10 | 390 | 59 → 97 | 100 | 100 | 100 | 89 | 92 | 0 |
| P10 | 1280 | 57 → 97 | 100 | 100 | 100 | 91 | 92 | 0 |
| P11 | 390 | 62 → 97 | 100 | 100 | 100 | 89 | 92 | 0 |
| P12 | 390 | 65 → 98 | 100 | 100 | 100 | 94 | 92 | 0 |
| P13 | 390 | 55 → 97 | 100 | 100 | 100 | 94 | 84 | 0 |

Ranges (baseline → final): G1 56-75 → 96-100, G2 42-71 → 93-99, G3 47-83 → 96-98. All 89 checks: 0 errors.

## Findings left (all warnings, deduped), with reason

- `hierarchy/font-sizes` (every screen, 7-10 sizes, limit 6): the dense UI uses 9.5-15px chrome text around a
  14.5px base. This is the recorded direction (`DESIGN.md`). The sizes are declared tokens now, but merging them would change the look.
- `hierarchy/body-text`: the 12.5px list-head and page subtitles (`.list-head p.muted`, `.pane-head p.muted`), the 13.5px
  empty-state body, the 13px reply context lines, the 12px From hint and the 12.5px invite organizer line. All are one-line
  secondary meta under a larger title or field. 16px would outrank what they describe, so they are kept, as in G1-G3.
- `token/color`: brand avatar colours (GitHub, npm, Cloudflare …: `#14a9ca`, `#00b0a6`, `#4ea0dc` …) and the label-chip hues
  come from the data and the brands. They are not palette colours.
- `token/spacing`: off-grid values such as gap/padding 5-6px in chips and kbd, 26-28px and 56-112px page insets and the
  72px phone list bottom pad (it clears the compose button). These are dense-row metrics of the recorded look. Snapping them
  would move every row. They were not declared as tokens because the task scoped tokens to type and radius.
- `token/font-size 0px` (L02, L07, L16, P11, T03): `.avatar.svc { font-size: 0 }` hides the fallback text behind the
  brand logo mask (UX v9-b). This is intended, not a size on the scale.
- Phone selection bar: with 44px buttons it scrolls sideways (it already did before; `overflow-x: auto`, no scrollbar).
  Read, Unread, Spam, Export, GitHub and Clear are past the edge until scrolled. Esc clears. Splitting the bar would change its behaviour.
- Not measurable here: the snapshot rows have no JS, so live-only states (disabled bulk buttons, computed sizes) are frozen at the step.
