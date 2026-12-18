# Compose redesign (desktop): study + plan

Study only, no app code. Scope: full compose (new mail, reply, reply all, forward, resend) and the inline reply
(`#reply-slot`), desktop >= 721px, light + dark. Phones (<= 720px) keep their layout; WPs must not regress them.
Mockup: `docs/plans/compose-mockup.html` (open in a browser; `?theme=dark`).

## 1. Findings (owner screenshot `/mnt/project-files/compose/owner-before.png`, dark, reply)

| # | Problem | Cause in code |
|---|---|---|
| F1 | From reads `<adam.urban@gmail.com> · via Gmail`; a 2-line hint + 2 links sit under it and compete with To | option label `Name <addr> · via X` even with no name (`templates.rs` ~L2158); `div.from-hint` always shown (`app.css` L666, `reader.css` L130+) |
| F2 | Empty Cc / Bcc rows take 80px | `label.row` Cc / Bcc always rendered and shown |
| F3 | Project / Follow up look like body text | borderless `select` in the same 92px label grid as inputs, no affordance |
| F4 | Mode switch, quote switch and Instant intro float in one row, same weight | `div.reply-bar` (RT::head) holds two `fieldset.seg` + a ghost button |
| F5 | Quoted original = one faint line at the bottom, "show / edit" | `details.quote-box` closed, `summary` 13px muted |
| F6 | Footer = wall of small text: summary, "· then Done" wrapped to a 2nd line, key hints | `footer.sheet-foot` flex-wrap: Send, `.send-later`, `p.send-summary`, `span.after-note` (composer.ts), hints `span.muted.small` |
| F7 | Send and the "Now" pill not grouped; "Now" pill looks like an input | `.send-later .when` styled as a field |
| F8 | Body has no visible field edge; "Attach" floats in space between body and quote | `textarea[name=body]` borderless; `.attach-bar` own row |
| F9 | Recipients are plain text (`m.kanzler@…`), no names | `input[data-recipients]` plain comma list |
| F10 | Hard-coded offsets tied to old label column: `.suggest` left 82px, `.separate-hint` 84px, `.from-hint` 84/96px | `app.css` L653, `compose-extra.css` L64-70, `reader.css` |

## 2. Design

Principle: **who → what → how**. Envelope (who) is compact and scannable, subject + body (what) is the main area,
options and send controls (how) are small labelled controls with clear affordance. One lime CTA (Send). Brand tokens
only (`app.css` `:root`: `--bg --pane --card --fg --fg2 --mut --line --line2 --edge --paper2 --acc --acc-sub --lime
--ink --lift-1 --lift-2`, radii `--r-field 12 --r-menu 14 --r-pill`, type `--t-*`, spacing `--sp-*`). No new colours.

### 2.1 Full reply (sheet in `#pane`, 720px measure)

```
 (<)  Reply                                                    [Instant intro]
 ┌ Reply │ Reply all │ Forward ┐                                  <- mode tabs, seg pill (ui 14/500)
 ┌───────────────────────────────────────────────────────────────────────┐
 │ (M) Matthias Kanzler · Dec 9, 10:18                               ⌄  │  <- context card (--pane, r-menu), 2 lines
 │     Guten Morgen, Herr Urban, vielen Dank für Ihre Anfrage …          │
 └───────────────────────────────────────────────────────────────────────┘
 From   [ Adam Urban ▾ ]  via Gmail                                   ⓘ    <- chip select; hint only on focus/ⓘ
 To     ( M Matthias Kanzler × )  ▏                          Cc   Bcc       <- chips skin; Cc/Bcc text toggles
 ─────────────────────────────────────────────────────────────────────────  (--line, one per visible row)
 Re: Unser Angebot                                                         <- subject, headline 17/23 600, no label
 ─────────────────────────────────────────────────────────────────────────
 [▣ Project  Keller1-Renovierung ▾]  [⏰ Follow up  No reminder ▾]          <- option chips (32px pills, --pane)
 ┌───────────────────────────────────────────────────────────────────────┐
 │ Hallo Herr Kanzler,                                                   │  <- body field: --bg, 1px --line2,
 │                                                                       │     r-field 12, padding 16/18,
 │ vielen Dank …                                                         │     body 15/24 --fg2, min 280px
 │ -- signature                                                          │     focus: 2px --acc ring
 │ ……………………………………………………………………………………………………………………………………………… │
 │ [📎 Attach]  report.pdf 1.2 MB ×                                       │  <- attach row = field's last line
 └───────────────────────────────────────────────────────────────────────┘
 ┌ ↩ Matthias Kanzler wrote · Wed 9 Dec 10:18      [Below│Selection│None] ⌄┐ <- quote card (--card, 1px --edge,
 │ ▏Guten Morgen, Herr Urban,                                             │    r-menu); open by default for
 │ ▏vielen Dank für Ihre Anfrage …   (first 6 lines, "Show all" / Edit)   │    reply: first 6 lines readable
 └───────────────────────────────────────────────────────────────────────┘
 ═════════════════════════════════════════════════ sticky foot ══════════
 [ ➤ Send │ Now ▾ ]  [then Done ▾]                Quotes Matthias · in Gmail thread  ⌨
    lime split pill   ghost chip                    meta, 1 line, ellipsis      key hints on hover / focus
```

### 2.2 New mail

Same sheet, title "New message"; no mode tabs, no context card, no quote card, no Follow up chip. Option chips row
holds Project only (plus "Send separately" chip when 2+ To, replacing the old `.separate-row`; hint text in its
tooltip + `separate-hint` line under the chip row when checked). Foot status: "New conversation".

### 2.3 Forward

Mode tab Forward active; quote card title "Forwarded message", open, no quote seg (as today: `data-quote-choice`
hidden); forwarded files listed in the attach row (`ul.att-fwd`). Instant intro hidden (as today).

### 2.4 Inline reply (`#reply-slot`, card in the thread)

```
 ┌ card (--card, 1px --edge, r-card 20, lift-1) ─────────────────────────┐
 │ Reply│Reply all│Forward                         [Full editor ↗]        │
 │ To ( M Matthias Kanzler × )                                  Cc  Bcc   │
 │ ┌ body field, min 140px ─────────────────────────────────────────────┐ │
 │ └ [📎] ──────────────────────────────────────────────────────────────┘ │
 │ ↩ Quoted text · Matthias Kanzler                    (closed)       ⌄   │
 │ [ ➤ Send │ Now ▾ ]  [then Done ▾]                    status …     ⌨    │
 └────────────────────────────────────────────────────────────────────────┘
```
From / Subject / option chips are rendered (draft + send need them) but folded behind a "Details" toggle
(`button[data-cx-details]`, `aria-expanded`) at the right of the To row; Instant intro and quote seg live in the
folded part / quote card. Quote card closed by default inline.

### 2.5 Component decisions

| Part | Decision | Tokens |
|---|---|---|
| Mode tabs | existing `fieldset.seg` radios; pill track `--pane`, checked = `--card` + lift-1 | `--t-ui` |
| Instant intro | ghost button right of the title row (not in the tab row) | `.btn-ghost.btn-sm` |
| Context card | 2-line clamp, avatar 24, `details` keeps open/close | `--pane`, `--r-menu` |
| Envelope rows | grid `56px 1fr auto`, min-height 40px, one `--line` under each visible row, label `--t-meta --mut` | |
| From | select drawn as chip (`--pane`, r-pill, 30px, `▾`); option text `Name` (or `addr` if no name) — address + provider move to a muted `span.cx-via` ("via Gmail") after it; `div.from-hint` (signature island anchor) collapsed, shown on `.cx-from:focus-within` or `ⓘ` toggle (`button[data-cx-hint]`) | |
| Recipients | **chip skin**, not a token editor: the input stays the source of truth (`name=to`, comma list). When the field is not focused and has a value, `recipients.ts` paints `span.cx-chips` (avatar initial on address hue, name or address, `×`) over the input and sets the input text transparent; focus shows the raw text. `×` removes that address from the input value and fires `input`. Zero data / draft / e2e change. | chip 26px, `--pane`, r-pill |
| Cc / Bcc | rows rendered with `placeholder=" "`, class `cx-cc` / `cx-bcc`; CSS hides `.cx-cc:not(.open):has(input:placeholder-shown)`; toggles `button[data-cx-show=cc|bcc]` in the To row add `.open` + focus. Programmatic fill (drafts, resend `fill()`, reply all) shows the row because `:placeholder-shown` is live. | `--mut` text buttons |
| Subject | no label column; input `--t-headline` 600, `--fg`, placeholder "Subject" | |
| Option chips | `div.cx-opts` flex wrap gap 8: each control is a pill `label.cx-opt` (icon 14 + `meta` label + borderless select), hover `--paper2`, focus ring `--acc`; Project keeps `div.row.cf-project` (test-asserted class) inside the row | 32px, `--pane`, r-pill |
| Body | `div.cx-body` wraps textarea + resend block + `.attach`: `--bg` field, 1px `--line2`, r-field, `:focus-within` 2px `--acc` ring; textarea borderless inside, auto-grow (composer.ts) | `--t-body` |
| Attach | `.attach-bar` = last line of the body field: ghost icon button "Attach" + `att-list` chips inline (wrap) | `--t-meta` |
| Quote card | `div.cx-quote` = `fieldset[data-quote-choice]` (moved from reply-bar, small seg) + `details.quote-box`: summary "↩ {name} wrote · {date}" (`--t-ui`), body = the `quote_body` textarea styled as reading text (`--t-body --fg2`, 2px `--line2` left rule, no box, auto height, max 6 lines until "Show all"); open for full reply/forward, closed inline | `--card`, 1px `--edge`, r-menu |
| Foot | sticky; left `div.cx-send`: Send (lime) + when select joined into one split pill (Send `r-pill` left half, `Now ▾` right half, 1px `--ink` 15% divider), then `after-note` as a ghost chip; right `div.cx-status`: `p.send-summary` one line ellipsis (`--t-meta --mut`), `p.draft-note` state, `span.cx-keys` hints (hidden; shown on `.sheet-foot:hover` / `:focus-within` or via `?`) | lime only on Send |
| Send tooltip | `title="Send  Ctrl/⌘ ↵"` on the submit | |
| Dark | same structure; tokens swap; body field `--bg` (#191919) inside `--card` (#232323) gives the edge | |

### 2.6 Markup contract (WP-1 produces, WP-2 styles and scripts)

Form gets class `cx` (`form#compose.pane-page.cx[.inline]`; attribute order `id` then `hx-post` unchanged). Direct
children of `div.sheet`, in order:

1. hidden inputs (`thread` / `draft`)
2. `div.reply-bar[data-island=reply …]` (reply only): `fieldset.seg` mode, `button[data-act=intro]`, `input[name=tz]`,
   `details.reply-ctx` (full only). **Quote seg moves out** (to 9).
3. `div.cx-env`: `div.cx-from` (`label.row` From with `select[name=from]` + `span.cx-via` + `button[data-cx-hint]`,
   then `div.from-hint` unchanged inside), `label.row.cx-to` (To input + `span.cx-tog` with
   `button[data-cx-show=cc]` `button[data-cx-show=bcc]` and inline-only `button[data-cx-details]`),
   `label.row.cx-cc`, `label.row.cx-bcc`, new-only `label.row.separate-row` + `p.separate-hint` (unchanged hooks),
   `label.row.cx-subject` (Subject input, label text kept as `span.sr-only`).
4. `div.cx-opts`: project field (`div.row.cf-project` unchanged), remind (`label.row.cx-opt` with `select[name=remind_days]`).
5. `div.cx-body`: `textarea[name=body]` (exact string `data-island="composer"></textarea>` kept for resend `fill()`),
   resend block (spliced by `fill()` right after the textarea, so it lands inside `cx-body`), `div.attach` (unchanged).
6. `div.cx-quote` (reply only): `fieldset.seg[data-quote-choice]` (same radios, same `hidden` for forward) +
   `details.quote-box[data-quote-box]` (same summary hooks `data-quote-title`, same `textarea[name=quote_body]`);
   `open` unless inline. Summary text: `{who} wrote · {date}` from the data RT::head already has.
7. `footer.sheet-foot`: `div.cx-send` (submit button with `title`, `send_later()` unchanged inside),
   `div.cx-status` (`summary_line`, inline `data-full-editor`, `span.cx-keys` = old hint span).

Kept byte-identical (tests / JS): every `name=`, `id="compose"`, `id="compose-project"`, `class="row cf-project"`,
`data-island` values, `data-recipients`, `data-from-hint`, `data-send-summary`, `data-full-editor`, `data-quote-*`,
`data-reply-ctx`, `data-sel-opt`, `data-act=intro`, `data-separate*`, `data-att*`, `data-resend*`, `data-when-*`,
option attribute order `value, selected, data-hint`, `name="bcc" type="text"` (resend `fill()` anchor), `.pane-title h1`.
Changed text: From option label (see 2.5); unit test `compose_from_shows_provider_and_selected_default` updated by
WP-1 (provider string moves to `data-via` / `span.cx-via`, hint text unchanged).

## 3. Work packages (parallel, strict file ownership)

Both branch from the integration branch. WP-1 pushes its markup commit (Task 1.1) first, early; WP-2 codes against
section 2.6 and merges WP-1's branch in once that commit lands, to see real markup. Merge order: WP-1, WP-2, shots.
Neither WP edits `reader.css` or `app.css`: new rules live in new files scoped under `#compose.cx`, which out-rank
the old `#compose .sheet .row` rules; dead old rules are removed in the shots step.

### WP-1: server markup + header area

Owns: `server/src/web/templates.rs` (`compose_in`, `attach_block` untouched, unit tests), `server/src/web/reply_templates.rs`,
`server/src/web/project_templates.rs` (compose field only), `server/src/web/state_templates.rs` (`remind_row`),
`server/src/web/compose_extra_templates.rs` (`send_later` only if needed), `server/src/web/resend_routes.rs` (only if an
anchor moves; it should not), `server/tests/{reply_inline,web,projects,outbox_resend,thread_state,compose_attachments}.rs`
(new asserts only), new `web/src/compose-head.css` (+ one import line in `web/src/main.ts` after `reader.css`),
`web/src/islands/recipients.ts` (+ new pure `web/src/recipients-core.ts` + test), `web/src/compose-extra.css` (`.separate-*`
only).

Tasks:
1.1 Markup per 2.6 (test first: extend `tests/reply_inline.rs` + `web.rs::reply_view_modes_and_quotes` with asserts for
    `class="pane-page cx"`, `data-cx-show="cc"`, `class="cx-quote"` containing `data-quote-choice`, `class="cx-body"`
    before `data-island="attachments"`, `data-cx-details` only inline; existing asserts stay green). Push.
1.2 From label + `span.cx-via` + `button[data-cx-hint]`; update the unit test strings.
1.3 `compose-head.css`: reply-bar / tabs / context card / envelope grid / From chip / Cc-Bcc collapse / subject /
    option chips / inline "Details" fold (`#compose.cx.inline:not(.details) :is(.cx-from,.cx-subject,.cx-opts){display:none}`
    + `.cx-cc/.cx-bcc` rules) / `.suggest` and `.separate-hint` offsets from a `--cx-label` var (fixes F10).
1.4 Recipient chip skin + Cc/Bcc/Details toggles in `recipients.ts`; pure `recipients-core.ts`: `parseList(value): {name, addr}[]`,
    `removeAt(value, i): string`, `hue(addr): number`; `node --test web/src/recipients-core.test.ts`.

Checks: CI steps (`AGENTS.md`), `node --test web/src/*.test.ts`, `pnpm build` in `web/`, e2e `progress.mjs`
(fills To / Subject, separate send), `v22-c.mjs` (draft restore into To / Cc must show chips + open Cc row).

### WP-2: body, quote card, footer, inline reply CSS + client JS

Owns: new `web/src/compose-body.css` (imported from `web/src/islands/composer.ts`, which is eager), `web/src/reply.css`,
`web/src/v22-b.css` (rewrite the v23 `order` block for the new children: `reply-bar` 0, `.cx-env` 1 (shows To only
unless `.details`), `.cx-body` 2, `.cx-quote` 3, `.sheet-foot` 4), `web/src/compose-extra.css` (`.send-later` only),
`web/src/attachments.css` (compose part), `web/src/islands/{composer,reply,compose-extra,drafts}.ts`, `web/src/sent.ts`,
`web/src/reply-core.ts`, `web/src/reply-slot-core.ts` (+ tests), e2e scripts `web/e2e/{v21-a,v22-b,v22-c,progress}.mjs`.

Tasks:
2.1 Body field + attach row (`.cx-body`, focus ring, auto-grow unchanged).
2.2 Quote card: reading style for `textarea[name=quote_body]` (auto height, 6-line clamp + "Show all" button
    `button[data-cx-quote-all]` created by `reply.ts`), seg in the card head, closed inline (`reply-slot-core.ts` rule
    test: inline opens closed, full opens open).
2.3 Foot: split Send pill (`.cx-send`), `after-note` becomes a button chip cycling Done / Waiting / Stays
    (`composer.ts::setAfter`, same `after` field and keys; Ctrl/⌘ Shift D / L unchanged), `.cx-status` one line,
    `.cx-keys` shown on hover / focus-within; `drafts.ts` inserts `p.draft-note` into `.cx-status` instead of before
    `.sheet-foot` (fallback: before foot when no `.cx-status`); e2e `.draft-note` selectors unchanged.
2.4 Inline reply: `v22-b.css` order + Details fold styling, Esc rules untouched; phone block keeps hiding the quote seg
    (`.cx-quote > .seg` instead of `.reply-bar > .seg + .seg`).

Checks: CI steps, `node --test web/src/*.test.ts`, `pnpm build` (app.js budget 250,000 B in `v21-measure.mjs`; CSS is
not in app.js), e2e on a fresh mock demo each: `v21-a.mjs`, `v22-b.mjs` (inline: no `data-reply-ctx`, Esc 1 / 2,
Full editor carries fields, send + undo), `v22-c.mjs` (drafts, `z` undo), `progress.mjs` (Send busy label, uploads wait).

### Final step (after both merge): cleanup + shots

Remove dead compose rules from `reader.css` L130-156 / L216-237 and `app.css` L653-672 (only those superseded by
`#compose.cx`); add shots to `web/e2e/brand-shots.mjs` (same loop, 1440x900 @2x, light + dark) into
`docs/design/compose/`:

| Shot | Steps |
|---|---|
| `reply` | open "Contract draft v3", `r`, Full editor (`[data-full-editor]`) |
| `reply-all-cc` | as reply, `a`, Cc row visible with chips |
| `new` | `c`, fill To with 2 addresses, Subject |
| `inline-reply` | open thread, `r` (existing shot) |
| `forward` | open a thread with attachments (demo 380), `Shift F` |
| `foot-hover` | reply, hover the foot (key hints shown) |

## 4. Risks

- Chip skin over a live input: caret / selection must work on focus; Playwright `fill` focuses first, so tests see
  the raw input. Screen readers read the input (chips `aria-hidden`).
- `:has(input:placeholder-shown)` needs `placeholder=" "` on Cc / Bcc; a value set by `fill()` (resend) renders the row.
- Moving the quote seg out of `div.reply-bar`: `reply.ts` queries from the form (ok); phone CSS selector changes.
- New CSS files must win over `reader.css` without `!important`: scope every rule under `#compose.cx`.
- Inline "Details" fold hides From: signature island still mounts (element is in the DOM, only `display:none` on
  the wrapper; signature.ts reads the select, not layout).
- WP-2 depends on WP-1's markup commit for visual checks; contract 2.6 is the interface.
