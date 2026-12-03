# After G3 fixes (v13 phase 2b, mock mode)

Group G3: pages, search, login, phone layouts (P01-P13 in `screens.md`). Checked with
`node design-check.mjs <url> --width 390,1280 --max 20` (steps as in `screens.md`), 3 rounds, then one
critique (`cascivo design see` at both widths, rubric `critique-rubric.md`) and one final check.
Score cell: before → after (m mobile, a a11y, c contrast, t tokens, h hierarchy). "Exit" = error count
is 0 (`design-check.mjs` itself always exits 0; `cascivo design check` exits non-zero on errors).

## Changes

- Rules tabs (`.tab`), sender-rules filter labels (`.rules-grp`, `.rules-all`), snippet inputs, signature
  New mail / Replies labels and compose inputs: 44px targets on phones (≤720px only).
- Sender-rules row checkboxes are wrapped in `label.pick-hit` (44×44 on phones); the table scrolls
  sideways on phones instead of cutting the Container / Added / Delete columns.
- Thread-row subject link (`a.line`): 44px tap box on phones via padding + negative margin (layout unchanged).
- Smart-rule names are `h2` (were `h3` under the page `h1`); Delete in a rule's actions turns red on hover.
- Login: the brand line is the page `h1` (same look).
- Phone compose: footer (Send) is sticky at the bottom, body min-height 180px; From-hint links 44px.
- Phone list: 72px bottom padding so the last row clears the compose button.
- Search chip bar on phones: edge fade + scroll padding as the sideways-scroll cue.
- Snippets, Signatures, Scheduled: content aligns with the page title (dropped the extra 14px inset);
  scheduled rows on phones put the time under the subject, actions on the right.

## Scores

| id | width | before → after | exit | findings left (reason) |
|---|---|---|---|---|
| P01 | 390 | 83 (m92 a100 c100 t23 h76) → 86 (m100 a100 c100 t23 h84) | 0 | token/*, body-text 12.5px subtitle, font-sizes (type scale, shared) |
| P01 | 1280 | 80 (m92 t2 h76) → 83 (m100 t2 h84) | 0 | same |
| P02 | 390 | 70 (m40 t17 h84; 1 err) → 85 (m100 t18 h84) | 0 | token/*, subtitle body-text |
| P02 | 1280 | 68 (m40 t0 h84; 1 err) → 83 (m100 t0 h84) | 0 | same |
| P03 | 390 | 86 (m92 t27 h92) → 88 (m100 t28 h92) | 0 | token/*, subtitle body-text |
| P03 | 1280 | 81 (m92 t4 h84) → 83 (m100 t5 h84) | 0 | same |
| P04 | 390 | 73 (m40 t28 h92; 1 err) → 88 (m100 t27 h92) | 0 | token/*, subtitle body-text |
| P04 | 1280 | 67 (m40 t6 h76; 1 err) → 82 (m100 t6 h76) | 0 | same + font-sizes |
| P05 | 390 | 87 (m100 t23 h92) → 88 (m100 t25 h92) | 0 | token/*, subtitle body-text |
| P05 | 1280 | 84 (m100 t6 h84) → 84 (m100 t7 h84) | 0 | same |
| P06 | 390 | 89 (m100 t53 h75; 1 err) → 93 (m100 t53 h100) | 0 | token/* |
| P06 | 1280 | 89 (h75; 1 err) → 93 (h100) | 0 | token/* |
| P07 | 390 | 92 (m100 t57 h92) → 92 (m100 t55 h92) | 0 | empty-state 13.5px body text (type scale) |
| P07 | 1280 | 92 (t71 h76) → 92 (t71 h76) | 0 | list-head subtitle 12.5px (type scale) |
| P08 | 390 | 83 (m50 t77 h92; 1 err) → 95 (m100 t76 h92) | 0 | token/* |
| P08 | 1280 | 81 (m50 t65; 1 err) → 94 (m100 t65) | 0 | token/* |
| P09 | 390 | 79 (m44 t69 h84) → 79 (m44 t69 h84) | 0 | `button.fact` 26px (shared empty state, G1's) |
| P09 | 1280 | 77 (m44 t53 h84) → 77 | 0 | same |
| P10 | 390 | 79 (m40 t71 h92; 1 err) → 94 (m100 t70 h92) | 0 | token/* |
| P10 | 1280 | 78 (m40 t63; 1 err) → 93 (m100 t63) | 0 | token/* |
| P11 | 390 | 81 (m40 t80 h92; 1 err) → 96 (m100 t79 h92) | 0 | token/* |
| P12 | 390 | 95 (m100 t73 h92) → 95 | 0 | token/* |
| P13 | 390 | 77 (m60 t29 h84) → 87 (m100 t29 h84) | 0 | from-hint 12px text (type scale), token/* |

a11y and contrast are 100 everywhere, before and after.

## Critique noes

Fixed: P01 Delete looks like the other actions (hover red); P02 390 table cut off (scrolls);
P03/P04/P05 content inset vs title; P05 390 truncated recipient/subject; P10 390 clipped chip bar (fade
cue); P11 compose button over the last row; P13 Send below the fold (sticky footer).

Left, with reason:
- P01 390 actions wrap to two rows: shortening "Apply to existing mail" is a copy change; kept.
- P02 bulk buttons look enabled with nothing picked: the snapshot has no JS; `rules.ts` disables them live.
- P02 Added column type, P03 snippet body blank lines: content shown as stored; minor, kept.
- P07 no operator help in the empty search state; P09 no "Search Gmail" link, facts counts are totals
  vs sidebar unread: new content / data semantics, not CSS.
- P09 focus ring on the first fact: `empty.rs` facts are G1's shared empty state.
- P11 stack members spacing, P12 image-banner buttons: G1 (stacks) and G2 (thread) blocks.
- P13 From-hint length, From select clipping: compose is G2's block; the hint copy is behaviour text.

## Needs for shared tokens / shell

- Type scale: 12.5px subtitles (`.pane-head p.muted`, `.list-head p`) and 13.5px empty-state body
  read as "body text below 16px" on every page; off-scale 14.5/10.5/9.5px; radius 7px (`--r`).
- `.empty-facts .fact` 26px target on phones (all empty states).
