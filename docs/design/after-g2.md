# After G2 (v13 phase 2b: thread, compose, dialogs; mock mode)

Group G2 = T01-T16 of `screens.md`. Each screen was checked with `node design-check.mjs <url> --width 390,1280 --max 20 [--steps …]`
(baseline, then up to 3 rounds of fixes), then one critique per subgroup (`cascivo design see` at 390 and 1280 plus
`references/critique-rubric.md`, done by separate agents). The noes that could be fixed with CSS, markup or copy were fixed, then a final check ran.
Score cell: before → after (m mobile, a a11y, c contrast, t tokens, h hierarchy). Exit: 0 = no errors.

## Changes (G2 rule blocks only)

- Thread view (`app.css`): page, head, toolbar, message, invite and on-device-AI spacing snapped to the 4px scale (28/56 → 32/48,
  6 → 8, 9/10/14/18 → 8/12/16).
- Invite card: title `h3` → `h2` (heading order under the thread `h1`), 20px; time line 16px; "1 guest" / "N guests" copy.
- Help dialog: `h2` 20px, section `h3` 16px in `--fg` (they were smaller than the body text), descriptions 16px, key chips wrap,
  one column below 40rem. This fixes the real sideways scroll at 320px (`kbd`s 4-18px past the edge).
- Compose / reply on phones or coarse pointers: 44px From/To/Subject inputs and selects (the sheet's own 38px rule overrode the
  shared phone size), 44px signature link, mode/quote segments and "Quoted text" toggle; body textarea min-height 280 → 160px on phones so Send is closer to the first screen.
- Reply context lines: `max-inline-size: 65ch` (were 93ch).
- Pickers: the label picker footer says "↵ toggle" (was "run"); applied labels also show "applied" next to the name; the move picker footer says "⇧↵ move + always";
  shorter snooze/remind placeholder ("Snooze until… e.g. 3h, fri 9"), no longer clipped at 390px.

## Scores

| screen | width | before → after | exit | critique noes fixed | findings left + reason |
|---|---|---|---|---|---|
| T01 | 390 | 95 → 96 (m100 a100 c100 t78 h92) | 0 | — | token/font-size, color, hierarchy/font-sizes: type scale and brand colours, out of scope |
| T01 | 1280 | 93 → 94 (m100 a100 c100 t67 h92) | 0 | — | same |
| T02 | 390 | 95 → 95 (m100 a100 c100 t77 h92) | 0 | — | same |
| T02 | 1280 | 93 → 94 (m100 a100 c100 t66 h92) | 0 | — | same |
| T03 | 390 | 95 → 96 (m100 a100 c100 t81 h92) | 0 | — | same |
| T03 | 1280 | 93 → 94 (m100 a100 c100 t67 h92) | 0 | — | same |
| T04 | 390 | 92 → 96 (m100 a100 c100 t87 h84) | 0 | title vs time weight; "guest(s)" | body-text `p.invite-organizer` 12.5px: secondary meta line, kept muted and small |
| T04 | 1280 | 90 → 93 (m100 a100 c100 t67 h84) | 0 | same | same |
| T05 | 390 | 72 → 72 (m40 a100 c100 t23 h92) | 1 | — | error `thread-row > a.line` touch target: list rows (G1); the preview pane has none |
| T05 | 1280 | 69 → 69 (m40 a100 c100 t10 h84) | 1 | — | same; list-head subtitle 12.5px (G1/shared) |
| T06 | 390 | 77 → 87 (m100 a100 c100 t30 h84) | 0 | Send closer to the first screen | body-text `from-hint` 12px: one-line caption under From; 16px would outweigh the field |
| T06 | 1280 | 74 → 85 (m100 a100 c100 t13 h84) | 0 | — | same |
| T07 | 390 | 69 → 84 (m100 a100 c100 t27 h68) | 0 | — | body-text `ctx-lines` 13px: preview of the quoted mail stays below the 14.5px draft |
| T07 | 1280 | 65 → 82 (m100 a100 c100 t10 h68) | 0 | — | same |
| T08 | 390 | 69 → 84 (m100 a100 c100 t27 h68) | 0 | — | same |
| T08 | 1280 | 65 → 82 (m100 a100 c100 t10 h68) | 0 | — | same |
| T09 | 390 | 67 → 82 (m100 a100 c100 t21 h60) | 0 | — | same |
| T09 | 1280 | 64 → 80 (m100 a100 c100 t9 h60) | 0 | — | same |
| T10 | 390 | 74 → 74 (m40 a100 c100 t32 h92) | 1 | — | error `screener-who > input.pick`: screener list behind the palette (G1) |
| T10 | 1280 | 69 → 69 (m40 a100 c100 t6 h84) | 1 | — | same |
| T11 | 390 | 54 → 75 (m40 a100 c100 t41 h92) | 1 | — | overflow fixed; error left: screener checkboxes behind the dialog (G1) |
| T11 | 1280 | 51 → 72 (m40 a100 c100 t30 h84) | 1 | — | same |
| T12 | 390 | 87 → 88 (m100 a100 c100 t29 h92) | 0 | placeholder clipped | tokens only |
| T12 | 1280 | 85 → 86 (m100 a100 c100 t13 h92) | 0 | — | tokens only |
| T13 | 390 | 87 → 88 (m100 a100 c100 t28 h92) | 0 | "↵ run" → toggle; faint applied mark | tokens only |
| T13 | 1280 | 85 → 85 (m100 a100 c100 t11 h92) | 0 | same | tokens only |
| T14 | 390 | 88 → 88 (m100 a100 c100 t30 h92) | 0 | "+ always" copy | tokens only |
| T14 | 1280 | 85 → 86 (m100 a100 c100 t14 h92) | 0 | same | tokens only |
| T15 | 390 | 70 → 70 (m40 a100 c100 t8 h92) | 1 | — | error: screener checkboxes behind the popover (G1) |
| T15 | 1280 | 68 → 68 (m40 a100 c100 t3 h84) | 1 | — | same |
| T16 | 390 | 70 → 70 (m40 a100 c100 t9 h92) | 1 | — | error: list row `a.line` (G1) |
| T16 | 1280 | 68 → 68 (m40 a100 c100 t0 h84) | 1 | — | same |

Critique: run on the screens at exit 0 (T01-T04, T06, T07, T09, T12-T14). Not run on T05, T10, T11, T15 and T16, because
their only errors come from the list behind them.

## Critique noes left (reason)

- Banner "Always from this sender" is a ghost button next to the bordered "Load remote images": on purpose, one primary action per banner.
- Toolbar "More" is a ghost button: v9-a direction (extras are ghost).
- Message 1 (text) is unframed and message 2 (HTML) is in a bordered iframe: they render different content types. The frame is the sandbox, so it stays.
- Invite date shows raw `2026-12-04 16:00 UTC`: this is how the data is formatted. The server has no time zone, so changing it means changing behaviour.
- Invite card above the message header: the card sits in the thread layout, and moving it changes structure.
- Reply/forward: Send is below the first screen at 1280×800 and 390. The mode, quote, context and Follow-up rows come before the body, so this is a structural change.
  "Follow up" on Forward: the feature exists (UX v4-c), so it stays.
- From value clipped ("me@example.con") at 390: the native select width.
- Label picker has no colour dots: that is a feature, not a fix.
- Move picker: descriptions clipped and kbd hints shown at 390. The descriptions ellipsize by design, and hints are shell-wide.

## Needs for shared tokens / shell

- The background list's errors (`input.pick`, `a.line`) dominate T05, T10, T11, T15 and T16 (owned by G1). Modal snapshots have no `inert` state, so the list behind is audited too.
- A type scale for 9.5-15px chrome text (hierarchy/font-sizes and token/font-size on every screen); radius 7px vs the 6/8 scale.
- The "Mock data" badge sits on the key-hint bar and cuts the hint text at 1280 (`mock::BADGE`, shell).
- The list-head subtitle is 12.5px (`p.muted`), flagged as body text on every list behind a dialog.
