# v15 design proposal: "Ink & paper" (adopted)

Re-verification of the current UI (after v13-v14) on mock data, and a prototype of a calmer look.
The prototype was an opt-in theme (`v15.css` scoped under `:root[data-theme-v15]`, `?v15=1`). It is now the
default look; see "Adopted" below. The critique and proposal sections describe the state before adoption.

## Adopted (2026-12-07)

- Tokens and rules live in `web/src/app.css` (`:root` / `:root[data-theme='dark']`, rules folded into the
  existing selectors). `v15.css`, `v15.ts`, the `?v15` switch, localStorage `theme-v15` and the
  `data-theme-v15` attribute in `public/theme-init.js` are gone. Light / dark switch unchanged.
- Bug fixes in base CSS: overview stack members no longer overlap (they use the shared row grid);
  `.chip.chip-warn` sizes to its text; `#pane` has no page-wide focus outline.
- Row alignment (owner feedback `v15/feedback-alignment.webp`): one column grid for plain rows, stack heads
  and stack members, in lists, overview quads and zen: `lead | sender (--sender-w) | subject 1fr | chips auto
  | time (--time-w 112px)`. Every subject starts at the same x; chips end against the time column. Stack heads
  put name + count in the sender column and the member subjects (up to two lines) in the subject column;
  stack members leave the sender cell empty and show their icon at its right end. `--sender-w` is 184px,
  148px at 721-1100px, 132px in quads, 104px in zen quads. Phones keep their own layout.
- Contrast (`web/design-check.mjs`, needs list 1440 / 390): `--warn` darkened to 0.47 so "need you" on a
  selected row passes 4.5:1. Remaining errors are pre-existing brand avatar tiles and `sr-only` text.
- Shots in `v15/after/` show the adopted look (mock mode, 1440 / 390, light / dark).

Method: `DEMO_MOCK=1 cargo run -p email-server --example demo`, Playwright, deviceScaleFactor 2,
1440 and 390 wide, light and dark, 10 screens (80 shots: `v15/before/`, `v15/after/`, JPEG q55).
Prior reviews (`baseline.md` … `final.md`) scored a11y/contrast/tokens; this pass looks at visual quality.

## Critique of the current look

Hierarchy
- Weight does not separate unread from read: almost every row carries 600-650 sender and subject, plus a
  bold time. The list reads as one bold block; unread mail has no clear edge.
- List title (16px) is the same size as row text at 1440 (zoom 1.04); the page has no anchor.
- Three grey planes (bar, sidebar, hints = `--side`; list = `--bg`; pane = `--pane`) frame the content
  with slabs instead of space. Sidebar active item is a filled accent pill, the loudest thing on screen
  after Compose.

Colour
- Avatar activity ring (v14-a) uses traffic-light green/yellow/red. Red reads as "error" on harmless senders
  (Postbox, Sentry, Trade Republic all get a red ring); it is the most saturated colour in most rows.
- Chips: "2 need you" (yellow fill + border), "Review requested", "Mentioned", tinted labels with fill,
  "3 new" grey pill, count pill: five fill styles in one row. Colour no longer means anything.
- Thread security chips ("Claims to be you", "New sender in this conversation") stretch to the full width
  of the header column (`.who` is a stretch flex column), so they look like red error bars.
- Dark mode: the message iframe is a pure white page on a near-black UI, the brightest area by far.

Density / typography
- Row line 2 (snippet) is close in tone to line 1 at 1440; time 12px bold competes with subject.
- Sidebar counts mix 680 bold (unread) and normal weights in neutral ink; scanning for "where is new mail"
  takes effort.

Consistency / bugs found
- Overview quads: stack members (`.quad .stack-items .thread-row`) take the 5-column quad grid; ref,
  subject and chips share column 3 and draw over each other ("#482 Review requested udget to HTT…").
  Visible in `before/overview-1440-*.jpg`. Pre-existing in the default look.
- After opening a thread, `#pane` shows a 2px accent focus outline around the whole page (dark shot).
- Phone thread: the blocked-images banner wraps into three lines with a boxed button.

Motion
- Fine as is (rise .12s, row leave). Only row hover snaps; v15 adds an 80ms background fade
  (off under `prefers-reduced-motion`).

## Proposal

One surface, hierarchy from weight and size, colour only for meaning:

1. Tokens: warm paper `--bg` (hue 85, chroma .003), ink `--fg` (hue 270), deeper accent (0.48 0.17 268).
   Bar, sidebar and hints use `--bg`; hairlines separate. Dark: blue-black ink background, warm text.
2. Unread = weight: read rows 450, unread sender 640 / subject 600; time 11.5px, never bold-ink.
3. Titles: list 22px/700 (20 on phones), thread 24px/700, tight tracking.
4. Sidebar (desktop): active item = ink text, faint wash, 3px accent bar; unread counts in accent;
   section heads small caps. Phone tab bar untouched.
5. Activity ring: neutral steps (dark / mid / light grey) at 1px; meaning kept, alarm removed.
6. Chips: "need you" keeps a warm tint (the one action signal); "new" and labels become text
   (label = dot + name); count pill without border; security chips size to their text, no fill.
7. Thread: ghost toolbar buttons with hairline (Reply stays the only filled button), no toolbar rule,
   larger sender name, rounder frame; dark mode dims the mail page (`brightness(.9)`); dashed images banner.
8. Overview: flat quad heads, focus = accent border only; the stack-member overlap is fixed in v15.css.
9. `#pane` loses the page-wide focus outline (focus still moves; inner controls keep their rings).

Recommended to port regardless of the theme: the quad overlap fix, the chip-warn width fix and the
`#pane` outline. Next steps if v15 is adopted: move tokens into `:root`, drop the scoped overrides, re-run
`design-check.mjs` (contrast of `--mut` on the warm paper was kept at the old L values, ≥ 4.5:1 expected).

Not changed: layout, spacing scale, `--ui-zoom`, row heights (`--row2` 60 → 62), keyboard UI, zen.
Known limits: screener cards, rules, signatures, identities and search pages only inherit tokens
(not reviewed shot by shot); the brightness filter also dims images in dark mode.

## Before / after

Left = before v15, right = adopted v15 (with the row grid).

### needs

| before 1440 light | after 1440 light |
|---|---|
| ![](v15/before/needs-1440-light.jpg) | ![](v15/after/needs-1440-light.jpg) |

| before 1440 dark | after 1440 dark |
|---|---|
| ![](v15/before/needs-1440-dark.jpg) | ![](v15/after/needs-1440-dark.jpg) |

| before 390 light | after 390 light |
|---|---|
| ![](v15/before/needs-390-light.jpg) | ![](v15/after/needs-390-light.jpg) |

| before 390 dark | after 390 dark |
|---|---|
| ![](v15/before/needs-390-dark.jpg) | ![](v15/after/needs-390-dark.jpg) |

### feed

| before 1440 light | after 1440 light |
|---|---|
| ![](v15/before/feed-1440-light.jpg) | ![](v15/after/feed-1440-light.jpg) |

| before 1440 dark | after 1440 dark |
|---|---|
| ![](v15/before/feed-1440-dark.jpg) | ![](v15/after/feed-1440-dark.jpg) |

| before 390 light | after 390 light |
|---|---|
| ![](v15/before/feed-390-light.jpg) | ![](v15/after/feed-390-light.jpg) |

| before 390 dark | after 390 dark |
|---|---|
| ![](v15/before/feed-390-dark.jpg) | ![](v15/after/feed-390-dark.jpg) |

### overview

| before 1440 light | after 1440 light |
|---|---|
| ![](v15/before/overview-1440-light.jpg) | ![](v15/after/overview-1440-light.jpg) |

| before 1440 dark | after 1440 dark |
|---|---|
| ![](v15/before/overview-1440-dark.jpg) | ![](v15/after/overview-1440-dark.jpg) |

| before 390 light | after 390 light |
|---|---|
| ![](v15/before/overview-390-light.jpg) | ![](v15/after/overview-390-light.jpg) |

| before 390 dark | after 390 dark |
|---|---|
| ![](v15/before/overview-390-dark.jpg) | ![](v15/after/overview-390-dark.jpg) |

### thread

| before 1440 light | after 1440 light |
|---|---|
| ![](v15/before/thread-1440-light.jpg) | ![](v15/after/thread-1440-light.jpg) |

| before 1440 dark | after 1440 dark |
|---|---|
| ![](v15/before/thread-1440-dark.jpg) | ![](v15/after/thread-1440-dark.jpg) |

| before 390 light | after 390 light |
|---|---|
| ![](v15/before/thread-390-light.jpg) | ![](v15/after/thread-390-light.jpg) |

| before 390 dark | after 390 dark |
|---|---|
| ![](v15/before/thread-390-dark.jpg) | ![](v15/after/thread-390-dark.jpg) |

### newsletter

| before 1440 light | after 1440 light |
|---|---|
| ![](v15/before/newsletter-1440-light.jpg) | ![](v15/after/newsletter-1440-light.jpg) |

| before 1440 dark | after 1440 dark |
|---|---|
| ![](v15/before/newsletter-1440-dark.jpg) | ![](v15/after/newsletter-1440-dark.jpg) |

| before 390 light | after 390 light |
|---|---|
| ![](v15/before/newsletter-390-light.jpg) | ![](v15/after/newsletter-390-light.jpg) |

| before 390 dark | after 390 dark |
|---|---|
| ![](v15/before/newsletter-390-dark.jpg) | ![](v15/after/newsletter-390-dark.jpg) |

### screener

| before 1440 light | after 1440 light |
|---|---|
| ![](v15/before/screener-1440-light.jpg) | ![](v15/after/screener-1440-light.jpg) |

| before 1440 dark | after 1440 dark |
|---|---|
| ![](v15/before/screener-1440-dark.jpg) | ![](v15/after/screener-1440-dark.jpg) |

| before 390 light | after 390 light |
|---|---|
| ![](v15/before/screener-390-light.jpg) | ![](v15/after/screener-390-light.jpg) |

| before 390 dark | after 390 dark |
|---|---|
| ![](v15/before/screener-390-dark.jpg) | ![](v15/after/screener-390-dark.jpg) |

### compose

| before 1440 light | after 1440 light |
|---|---|
| ![](v15/before/compose-1440-light.jpg) | ![](v15/after/compose-1440-light.jpg) |

| before 1440 dark | after 1440 dark |
|---|---|
| ![](v15/before/compose-1440-dark.jpg) | ![](v15/after/compose-1440-dark.jpg) |

| before 390 light | after 390 light |
|---|---|
| ![](v15/before/compose-390-light.jpg) | ![](v15/after/compose-390-light.jpg) |

| before 390 dark | after 390 dark |
|---|---|
| ![](v15/before/compose-390-dark.jpg) | ![](v15/after/compose-390-dark.jpg) |

### palette

| before 1440 light | after 1440 light |
|---|---|
| ![](v15/before/palette-1440-light.jpg) | ![](v15/after/palette-1440-light.jpg) |

| before 1440 dark | after 1440 dark |
|---|---|
| ![](v15/before/palette-1440-dark.jpg) | ![](v15/after/palette-1440-dark.jpg) |

| before 390 light | after 390 light |
|---|---|
| ![](v15/before/palette-390-light.jpg) | ![](v15/after/palette-390-light.jpg) |

| before 390 dark | after 390 dark |
|---|---|
| ![](v15/before/palette-390-dark.jpg) | ![](v15/after/palette-390-dark.jpg) |

### zen

| before 1440 light | after 1440 light |
|---|---|
| ![](v15/before/zen-1440-light.jpg) | ![](v15/after/zen-1440-light.jpg) |

| before 1440 dark | after 1440 dark |
|---|---|
| ![](v15/before/zen-1440-dark.jpg) | ![](v15/after/zen-1440-dark.jpg) |

| before 390 light | after 390 light |
|---|---|
| ![](v15/before/zen-390-light.jpg) | ![](v15/after/zen-390-light.jpg) |

| before 390 dark | after 390 dark |
|---|---|
| ![](v15/before/zen-390-dark.jpg) | ![](v15/after/zen-390-dark.jpg) |

### categories

| before 1440 light | after 1440 light |
|---|---|
| ![](v15/before/categories-1440-light.jpg) | ![](v15/after/categories-1440-light.jpg) |

| before 1440 dark | after 1440 dark |
|---|---|
| ![](v15/before/categories-1440-dark.jpg) | ![](v15/after/categories-1440-dark.jpg) |

| before 390 light | after 390 light |
|---|---|
| ![](v15/before/categories-390-light.jpg) | ![](v15/after/categories-390-light.jpg) |

| before 390 dark | after 390 dark |
|---|---|
| ![](v15/before/categories-390-dark.jpg) | ![](v15/after/categories-390-dark.jpg) |

