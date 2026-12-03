---
version: alpha
name: "cascivo light"
description: "Design tokens of the cascivo \"light\" theme. Rules for building pages with them follow."
colors:
  primary: "oklch(0.5 0.15 262)"
  on-primary: "oklch(0.985 0 0)"
  accent: "oklch(0.5 0.15 262)"
  background: "oklch(0.995 0.002 262)"
  surface: "oklch(0.975 0.004 262)"
  text: "oklch(0.25 0.015 262)"
  text-muted: "oklch(0.5 0.016 264)"
  border: "oklch(0.928 0.006 264)"
  destructive: "oklch(0.54 0.188 22)"
  success: "oklch(0.648 0.15 145)"
  warning: "oklch(0.768 0.145 75)"
  info: "oklch(0.546 0.224 250)"
typography:
  display:
    fontFamily: "system-ui, -apple-system, 'Segoe UI', Roboto, 'Helvetica Neue', sans-serif"
    fontSize: "2.25rem"
    fontWeight: 600
    lineHeight: 1.25
  heading:
    fontFamily: "system-ui, -apple-system, 'Segoe UI', Roboto, 'Helvetica Neue', sans-serif"
    fontSize: "1.5rem"
    fontWeight: 600
    lineHeight: 1.25
  body:
    fontFamily: "system-ui, -apple-system, 'Segoe UI', Roboto, 'Helvetica Neue', sans-serif"
    fontSize: "1rem"
    fontWeight: 400
    lineHeight: 1.5
  label:
    fontFamily: "system-ui, -apple-system, 'Segoe UI', Roboto, 'Helvetica Neue', sans-serif"
    fontSize: "0.875rem"
    fontWeight: 500
    lineHeight: 1.5
  caption:
    fontFamily: "system-ui, -apple-system, 'Segoe UI', Roboto, 'Helvetica Neue', sans-serif"
    fontSize: "0.75rem"
    fontWeight: 400
    lineHeight: 1.5
rounded:
  none: "0px"
  sm: "0.25rem"
  md: "0.375rem"
  lg: "0.5rem"
  xl: "0.75rem"
  full: "9999px"
spacing:
  "1": "0.25rem"
  "2": "0.5rem"
  "3": "0.75rem"
  "4": "1rem"
  "6": "1.5rem"
  "8": "2rem"
  "12": "3rem"
  "16": "4rem"
motion:
  fast:
    duration: "100ms"
    timingFunction: "cubic-bezier(0, 0, 0.2, 1)"
  base:
    duration: "200ms"
    timingFunction: "cubic-bezier(0, 0, 0.2, 1)"
  slow:
    duration: "300ms"
    timingFunction: "cubic-bezier(0.4, 0, 0.2, 1)"
---

<!-- Written by `cascivo design init --theme light`. Edit freely; re-run with --force to reset. -->

## Overview

This project uses cascivo: React components styled with layered CSS and design tokens. The values above are the `light` theme (`data-theme="light"`) with this project’s direction laid over it. Before writing a page, run `npx cascivo design plan "<brief>"` for its structure; after, `npx cascivo design check <url>`.

**Direction.** This project has a chosen look; the tokens above already hold it. Signature element: Dense two-line thread rows: sender, subject, tinted label chips and time over a muted snippet, with kbd hints on every action. Use it once, where it counts. Composition move: Density flip: mail as a tight ruled ledger in a sidebar, list and reading-pane split, calm grey-blue light and dark, one blue accent. The plan's slots fix what the page says and in what order; this move decides how it is laid out.

Put this in the page stylesheet, after the theme:

```css
:root {
  --cascivo-color-primary: oklch(0.5 0.15 262);
  --cascivo-color-accent: oklch(0.5 0.15 262);
  --cascivo-color-background: oklch(0.995 0.002 262);
  --cascivo-color-surface: oklch(0.975 0.004 262);
  --cascivo-color-text: oklch(0.25 0.015 262);
  --cascivo-font-display: system-ui, -apple-system, 'Segoe UI', Roboto, 'Helvetica Neue', sans-serif;
  --cascivo-font-sans: system-ui, -apple-system, 'Segoe UI', Roboto, 'Helvetica Neue', sans-serif;
}
```

## This app (recorded current look, v13 phase 1)

The tokens above are the light theme of `web/src/app.css`; the app keeps its own names on `:root`
and maps them to `--cascivo-color-*` there. Record, not invention:

- Light: bg `oklch(0.995 0.002 262)`, sidebar `oklch(0.975 0.004 262)`, pane `oklch(0.982 0.003 262)`,
  card `#fff`, fg `oklch(0.25 0.015 262)`, muted `oklch(0.54 0.014 262)`, lines `oklch(0.925/0.87 …)`,
  accent `oklch(0.5 0.15 262)` (hover 0.44, subtle bg 0.955, accent text 0.43).
- Dark (`data-theme="dark"`, default follows `prefers-color-scheme`, toggle stored in `localStorage.theme`):
  bg `oklch(0.19 0.008 262)`, sidebar 0.165, card 0.225, fg `oklch(0.93 0.006 262)`, muted 0.66,
  accent `oklch(0.74 0.13 262)` with dark text on it.
- Status hues: ok 152, bad 25, merged 305, warn 65/85. Label chips and avatars are tinted by a per-label hue `--h`.
- Type: one system-ui stack, `--mono` for kbd/refs; base `--fs` 14.5px (app UI is denser than the 16px body
  rule; rows are scanned, not read).
- Scales: `--row` 42px, `--row2` 60px (two-line rows; 66px in zen), radius `--r` 7px, whole-UI zoom
  `--ui-zoom` 1 / 1.04 (>=1280) / 1.15 (>=1600) / 1.34 (>=2000) / 1.66 (>=2800). Scale by tokens, not per-element px.
- Layout: sidebar + list + optional reading pane; one column below 1100px; phone layout below 720px.
- Shadows only on floating things (palette, popovers, dialogs). Motion in `motion.css`, off under reduced motion.

## Colors

Semantic names, OKLCH values. `primary` is the one main action per view, `accent` the one highlight, `destructive` only what deletes. Text on `primary` uses `on-primary`. In CSS, write `var(--cascivo-color-<name>)`; other themes remap the names, so never copy a value.

## Typography

One family (system-ui, -apple-system, 'Segoe UI', Roboto, 'Helvetica Neue', sans-serif) on a fixed scale. One `display` or h1 per page; headings descend without skipping a level. Body text runs 45–75 characters per line. No sizes between steps.

## Layout

Spacing comes from the scale above (`gap={4}` is 1rem). Mobile-first from 320px; breakpoints only at 30rem, 40rem, 64rem and 80rem, container queries preferred. Coarse-pointer targets are at least 44px. Use logical properties so RTL works.

## Elevation & Depth

Flat by default. Separate regions with `border` first; shadows are for things that float (menus, dialogs, popovers).

## Shapes

Controls use `rounded.md`, surfaces `rounded.lg`, pills `rounded.full`. The theme owns radii: never hard-code one.

## Motion

`fast` for hover and press, `base` for things that open, `slow` for whole-region changes. Animate to explain a change of state, not to decorate an entrance. Everything stops under `prefers-reduced-motion`.

## Do's and Don'ts

- Do design the empty, loading and error state of every data region, not only the full one.
- Do keep one primary action per view and give every control an accessible name.
- Do take components from the registry (`npx cascivo add <name>`) and check props before use.
- Do put custom CSS in `@layer cascivo.override`.

Banned, because they mark a page as machine-made:

- Don’t fill a section with a generic grid of three identical icon cards.
- Don’t put a small uppercase eyebrow label above every heading.
- Don’t fade-and-slide every block up on scroll; no default entrance motion.
- Don’t hard-code colours (`#fff`, `rgb()`, `oklch()`): use the tokens.
- Don’t write raw `px` for spacing, type or radii: use the scales.
- Don’t add gradient text, glow, or a purple-to-blue gradient as decoration.
- Don’t wrap everything in a card, or nest cards.
- Don’t centre body text or long lists.
- Don’t use emoji as icons; use `@cascivo/icons`.
- Don’t write filler copy ("Unlock the power of…", "Seamless", "Elevate").
- Don’t hide content on small screens; move it to a drawer, sheet or disclosure.
