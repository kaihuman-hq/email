# Compose redesign: clear hierarchy for reply, reply all, forward and new mail

## Summary

The owner reported that the compose / reply view made information hard to find. All compose forms now use
one markup (`form#compose.cx`, plan `docs/plans/compose-plan.md` §2.6) and one visual order:

1. Mode tabs (Reply / Reply all / Forward) and Instant intro.
2. Context card: the message you answer, two lines.
3. Envelope: From chip (`name · address via provider`, ⓘ for details), recipient chips with avatars,
   Cc / Bcc as quiet toggles (rows show only when used), subject as a bold line.
4. Options as small pills: Project, Follow up.
5. Body field, with the attach row as its last line and file chips in it.
6. Quote card: "Maya wrote · time", quote choice, the quoted text clamped to 6 lines with "Show all".
7. Sticky foot: lime Send + "Now ▾" in one split pill, then the after-send chip (Done / Waiting /
   Stays), the "what gets sent" line, and key hints on hover.

The inline reply under the thread is the same form as a card: To only (plus "Details"), body, a closed
quote card, and a one-line sticky foot with "Full editor". Phones (390 px) get the same order, with one
row per field and a solid foot.

## Before / after

- Before: `/mnt/project-files/compose/owner-before.png` (owner screenshot, dark, reply).
- After (`docs/design/compose/`, light + dark, 1440x900 @2x; phone 390 px @3x):
  `compose-reply`, `compose-reply-all`, `compose-forward`, `compose-new`, `compose-inline`,
  `compose-details` (Cc + Bcc filled, PDF attached), `compose-phone` (inline reply),
  `compose-phone-full` (full editor).
  Regenerate them with `node web/e2e/brand-shots.mjs --out=docs/design/compose --only=compose-reply,…`
  against a fresh mock demo (`DIST=web/dist` serves a local web build).

## Changes in the final step

- app.js 250,013 -> 247,756 B (budget 250,000): recipient autocomplete (`islands/recipients.ts`) is a
  chunk that `composer.ts` loads on demand and `mount.ts` preloads on idle.
- Full editor: Send never stuck to the bottom, because `.sheet` had `overflow: hidden` (it became the
  sticky scroll box). Now the foot stays in view and the pane title covers what scrolls under it.
- Inline card: the dock fade no longer covers the card's foot, and there is no paint strip over its
  bottom edge.
- `composer.ts` reads the inline placement from `#reply-slot`, not from the `inline` class (an htmx settle
  race). The inline body sizes in the next frame: `r` to focused body at 4x CPU is now ~105-127 ms
  (it was ~150-165 ms on a release build; target ≤ 150).
- Quote title: `data-said` holds the short "X wrote · time", so Forward -> Reply shows it, not the long
  attribution.
- Phone: Cc / Bcc / Details are quiet text buttons, From is one line with ⓘ, the subject uses the full
  width, Project / Follow up are pills, and the full editor's foot is solid (Send, Now, then Done).
- Review fixes: field labels use `--fg2` (contrast in dark), a calmer body focus ring, body text in `--fg`,
  full-editor body `rows=9` (was 14), so the quote card shows on a 900 px screen.
- Dead CSS removed from `reader.css` (old direct-child Send selectors, the foot gradient, and the old
  inline summary / key-hint rules).

## Checks

- `cargo fmt --all --check`, `cargo clippy … -D warnings`, `node scripts/deny.mjs`,
  `cargo nextest run --workspace --locked --profile ci` (1311 passed), doc tests: pass.
- `node --test web/src/*.test.ts`: 283 pass. `pnpm build`: pass.
- e2e on a fresh release mock demo for each script: `v21-a`, `v22-b`, `v22-c`, `progress`, `v21-measure`
  (app.js under budget): pass.

## Gaps

- The signature shows as raw markdown in the textarea (it is rendered when sent). The body starts with
  two empty lines above `-- `.
- In `v22-b`, "undo after send and Done" reads the "Cancelled" toast in a race: 1 failure in 5 runs, and
  it passes when run again.
- The phone inline reply hides the after chip and the summary (no room). The full editor shows them.
- An empty Cc row folds when you click the Bcc toggle (rows fold on blur while they are empty).
