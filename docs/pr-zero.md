# Inbox zero: Sweep, learned rule suggestions, notice kinds, expiry, Screener destination

## Summary

The app now helps the owner reach inbox zero in about two minutes a day (plan `docs/plans/zero-plan.md`).
Migration 043. API: `docs/workflow-api.md`, "Inbox zero".

- **Sweep (`g q`, sidebar, Overview button, Today card on mobile):** open mail in batches, one key each.
  Batches: old codes / shipping / order mail, CI runs superseded by a passed run, mail you usually delete,
  notices in Needs answer (default: move to Feed and save a rule), unread Feed stacks (unsubscribe + delete),
  stale to-dos, the rest. `Enter` takes the suggestion, `s` skips, `z` undoes, `Space` shows the mail.
  A one-time setup card turns on plain notice rules and Feed / Records expiry.
- **Rule suggestions:** every Done / Delete / Move is logged (`triage_log`). When a sender or stack crosses a
  bar, the toast (desktop) or undo pill (mobile) asks "Send X to Records?". Yes writes a plain smart rule.
  Also on stack and whole-folder bulk actions. Never a delete suggestion for people.
- **Notice kinds:** codes, shipping, order, CI, receipt and more are classified at ingest. Rules can match on
  them and `keep_newest` keeps only the newest of a stack.
- **Feed / Records expiry, Screener destination, daily nudge:** settings rows; the Screener preselects Feed or
  Records for machine senders.
- **Mobile:** Today Sweep card, deck with options sheet, undo pill with suggestion, suggested rules on Rules,
  Settings rows, Screener suggestion.

## Fixes in the merge round (WP-Q)

- A batch acted on no longer comes back: moved threads skip the Sweep for 24 h, and the client drops batches a
  stale list refresh brings back. The e2e now needs one Enter per batch (was 44 for 26 batches).
- A passed CI run joins the batch of the runs it superseded (one key instead of two).
- `keep_newest` moves are logged. A failed unsubscribe deletes nothing.
- Sweep count in the sidebar and on the Overview button; hint bar shows Sweep keys on `/sweep`.
- Mock demo covers the mobile pill suggestion and the Screener suggestion on the server back end.

Owner's case on the demo (Needs answer notices -> Sweep -> zero): `g q` + 6 Enter = 8 keys for the owner's
notices; 11 on the demo, where three unrelated demo batches come first.

## Checks

- `cargo fmt --check`, clippy `-D warnings`, `node scripts/deny.mjs`, nextest (1308 passed), doc tests.
- `node --test web/src/*.test.ts` (274), mobile cores (337).
- `web/e2e/sweep.mjs` and `mobile/e2e/flow.mjs --only=zero` (server and fixture back ends) on a fresh mock demo.

## Screens

Desktop `docs/design/zero/` (light + dark): `desktop-sweep`, `desktop-batch-open`, `desktop-setup`,
`desktop-zero-end`, `desktop-overview`, `desktop-toast-light`.
Mobile `docs/design/mobile/zero/` (light + dark): Today card, setup, deck, sheet, undo pill, end, pill
suggestion, rule suggestions, settings, Screener suggestion.

## Gaps

- Home "Auto-archived" line not built; snooze is not logged in `triage_log`.
- The daily nudge is not run end to end (push to a real device stays manual).
- Suggestion toast screenshot in light only.
