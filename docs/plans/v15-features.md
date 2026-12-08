# v15 features: gap list vs HEY and Superhuman

Scope: a single-user, keyboard-first client. Already shipped (v3-v14, see `docs/agents/project.md`):
Screener, Imbox-like containers (Needs answer / Feed / Records), Set aside, Reply later (Needs answer),
Bubble up / snooze, follow-up reminders, mute, send later, undo send, snippets, one-click unsubscribe,
split views (containers, stacks, Overview), command palette, AI summaries / quick replies, signatures,
search operators, notifications, To do, sender categories.

## Gaps

Value (V) and complexity (C) on 1-3 (3 = high).

| Gap | Source | V | C | Note |
|---|---|---|---|---|
| Draft autosave + restore | Superhuman auto drafts, Gmail | 3 | 1 | Typed text is lost on Esc / reload today. Local (per browser) is enough for one user. |
| Tracking-pixel defence | HEY spy-pixel blocker | 3 | 1 | Images are blocked, but "Load images" (`i`) also fires the trackers. |
| Instant intro | Superhuman `⌘⇧I` | 2 | 1 | Move the introducer to Bcc and thank them. |
| All mail from this sender | Superhuman contact panel, HEY | 2 | 1 | `from:` search one key away. |
| Gmail / Superhuman key conventions | Gmail, Superhuman | 2 | 1 | `g i` inbox, `g l` label, `* r` / `* u` select read / unread, `.` more actions. |
| Attachments in compose | Gmail, Superhuman | 3 | 3 | Needs multipart upload, outbox blob storage, `build_mime` parts. Done in v17 (`docs/plans/v17-attachments.md`). |
| Attachment download / Files view | HEY Files | 3 | 3 | Bodies are not stored raw: needs an IMAP part fetch on demand. Done in v17 (download; no Files view). |
| Server-side drafts (Gmail Drafts sync) | Gmail, Superhuman | 2 | 3 | IMAP APPEND to `[Gmail]/Drafts` + edit loop. Later; local autosave covers the loss. |
| Rename thread / merge threads | HEY | 1 | 2 | Local-only overrides. Later. |
| Clips (save highlighted text) | HEY | 1 | 2 | Selection inside sandboxed frames is not readable. Skip. |
| Focus & Reply (answer a batch) | HEY | 2 | 2 | Zen + `r` already gets close. Later. |
| Read receipts / send tracking | Superhuman | 0 | 2 | Against the privacy goal. Skip. |
| Team comments, share thread | Superhuman | 0 | 3 | Single user. Skip. |
| Calendar availability | Superhuman | 1 | 3 | Agenda exists; scheduling links out of scope. |

## Picked (v15)

1. **Draft autosave**: compose, reply, reply all, forward save to localStorage while typing
   (`draft-core.ts`, pure + tested; `islands/drafts.ts`). Reopening restores with a "Draft restored ·
   Discard" note; sending clears it. Esc closes and keeps the draft.
2. **Tracker defence**: `web/templates/trackers.rs` (pure) finds tracking pixels in sanitized HTML (known
   tracker hosts, or images sized 0-2 px). Their `data-src` is dropped in the frame, so "Load images" never
   fires them; the message header shows "N trackers blocked" with the hosts in the tooltip.
3. **Instant intro**: reply form button + palette "Instant intro" (+ `Ctrl/⌘ Shift I` in the composer where
   the browser allows it): switches to Reply all, moves the original sender to Bcc and starts the body with
   "Thanks {first} (moved to Bcc)!". Pure `intro-core.ts`.
4. **All mail from sender**: palette "All mail from this sender" and the sender address in the thread header
   links to a `from:<addr>` search. No new key (keeps the key space small).
5. **Key conventions** (no conflicts, `z` undo and `Shift U` unread kept): `g i` = Needs answer (the inbox),
   `g l` = go to a label (palette label list), `* r` / `* u` = select read / unread, `.` = More actions
   (palette). Cheatsheet and palette show them; `a` / `Shift F` added to the cheatsheet.

Not changed on purpose: Gmail `f` (forward) is our filter chord prefix (`Shift F` forwards); Gmail `v`
(move) is our preview (`m` moves); Gmail `m` (mute) is `Shift M`; `n` / `p` (next / previous message) are
"needs you" / kaihuman and messages are never collapsed, so `;` / `:` are not needed.
