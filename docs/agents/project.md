# Project notes

Notes for AI agents that are specific to this repository. `CLAUDE.md` imports this file; edit it
freely, template updates never touch it.

- What this project is: single-binary personal web email client (Gmail IMAP store + Cloudflare/Resend/SES sending). Spec: `docs/spec.md`; Phase 1 decisions: `docs/phase1-plan.md`.
- Commands beyond the CI steps in `AGENTS.md`: `pnpm install && pnpm build` in `web/` (embedded via rust-embed); `cascivo-web build landing --out landing/dist`; run server with `EMAIL_CONFIG=config.toml cargo run -p email-server`.
- Conventions and decisions: crate `server/` (binary `email`); backend on Fly.io (`deploy/`), `web/` + `landing/` on Cloudflare Pages; outbox never re-sends after provider success (`sent_unarchived` = APPEND pending).
- Workflow backend (stacks, needs-action, labels, spam, smart rules): `docs/workflow-api.md`; every local action is mirrored to Gmail via `ImapCommand::SetLabels` / `SetFlags`.
- Phase 3: AI (`triage/ai.rs`) is optional and never on the sync path (worker `run_worker` + on-demand routes, cache `ai_cache` keyed by latest gm_msgid); `.ics` text stored in `message_ics` at ingest (`ics.rs`), RSVP goes through the outbox; agenda in `calendar/`. Phase 3 routes/markup live in `web/ai_routes.rs` + `web/ai_templates.rs` (fragments render empty when the feature is off).
  Known gaps: RSVP `.ics` goes out as an attachment (Gmail applies it; Outlook wants an inline `text/calendar` alternative part, needs a `build_mime`/provider change); agenda "Today" uses the UTC date and events keep their own offsets.

- UX v3: quick preview (`v`) renders the sanitized HTML in the same sandboxed iframe as the thread view (`message_frame` in `templates.rs`); blocked remote images show a banner (`i` or click loads them; "always from this sender" is a localStorage list in `images.ts`). Recipient autocomplete: `GET /contacts/suggest?q=` (`db/contacts.rs`, sent-to weighs 5x, own identities excluded) + `islands/recipients.ts`; compose has a Bcc field.
- On-device AI (`web/src/local-ai/`, Chrome Gemini Nano; feature-detected, hidden when unavailable, nothing leaves the browser, download progress shown). Fits small models: short-context, constrained-output, low-stakes tasks. Shipped: thread TL;DR (Summarizer `tldr`), quick replies (Prompt API, JSON-schema constrained, 3 replies, click fills reply form), suggest existing label (Prompt API, `enum` of labels + `none`), compose Shorter/Friendlier/More formal (Rewriter, selection or whole draft, undo). Not worth it on Nano: long-thread summaries beyond ~6k chars (we truncate newest-biased), factual extraction, free-form replies that must commit to dates/amounts, non-English. Candidates later: subject suggestion (Writer), proofread (Proofreader), translate (Translator).
- UX v4-b: `gmail_smtp` provider is the default sender; Dev view `/dev` + `[dev]` config + smart-rule `move_to_dev`; export routes `/export/*`; plain-words smart rules on-device (`web/src/local-ai/rule.ts`, preview fills the editor, never saves); sender rules view `GET /rules?q&domain&decision&group=domain` + `POST /rules/bulk` (`web/rules_routes.rs`, `rules_templates.rs`, `web/src/rules.ts`; old `routes::rules_view`/`templates::rules_view` are unused).

- UX v4-c (productivity; chosen for value/complexity in a single-user keyboard-first client; API in `docs/workflow-api.md`, last two sections):
  1. Snooze (`h`; presets or typed `3h`, `2d`, `fri 9`, `2026-12-24`): thread goes to `done` + Gmail label `Snoozed`, wakes into its old container flagged "needs you"; new mail ends it.
  2. Follow-up reminder (`H`, or "remind" select in the reply form): back to Needs answer + flagged when nobody answered by then; local only.
  3. Mute (`M`): archive + Gmail label `Muted`; later mail on the thread is archived read.
  4. Set aside (`s`): pinned across containers (`/view/set-aside`), mirrored as Gmail star (`\Flagged`, visible in iOS Mail).
  5. Send later (compose "Send" menu, `Ctrl/⌘ Shift ↵`): a queued outbox row with a far `send_at`; `/outbox/scheduled` lists, cancels, sends now.
  6. Snippets (`;name` + Space/Tab in the composer, `{first}` / `{date}`; page `/snippets`).
  7. One-click unsubscribe (`Shift O`; `Shift U` is mark unread): RFC 8058 POST > mailto via outbox > link; then Done.
  Code: `db/thread_state.rs`, `web/state_*.rs`, `workflow/timers.rs` (30 s tick; snooze wake, reminders), `web/compose_extra*.rs`, `db/snippets.rs`, `unsubscribe.rs`; browser: `islands/state.ts`, `islands/compose-extra.ts`, `when.ts` (all times are computed in the browser, the server has no time zone). Migrations 007 (thread state) and 008 (snippets); v4-b has 006 (dev), v4-a 009-011 (sender index, trash).
  Skipped: thread notes, VIP senders, bundles digest (lower value here, or overlap with stacks / "needs you"). Gaps: a star set in Gmail does not pin locally; Snoozed / Set aside / Scheduled are reached through the palette (no sidebar entries; the `Snoozed` Gmail label does show under Labels); a reminder undo clears rather than restores an earlier one.
- UX v5-a (From / Gmail identity): `Config::apply_gmail_defaults` always prepends the Gmail account as an identity (provider `gmail`; an explicit identity with that address is kept, not duplicated) and makes it the default; `[gmail] default_identity = false` opts out (explicit `default = true`, else first custom identity). Compose From options read `Name <addr> · via Gmail|Resend|Cloudflare|SES` (`ProviderConfig::label`) with a muted hint line (`data-from-hint`, updated by `fromHint` in `islands/compose-extra.ts`); replies still pick the identity the original was addressed to.

- UX v5-a: stack move/delete: stack head buttons Move (`m`) / Delete (`#`) call `POST /groups/move|trash|rule` (`web/stack_routes.rs`, client `moveStack`/`trashStack` in `islands/actions.ts`) for ALL threads of the stack; moving to needs-answer/feed/paper-trail upserts one smart rule per stack key (`db/smart_rules.rs::upsert_stack_rule`, no migration), delete makes no rule. Details and precedence: `docs/workflow-api.md`, "Stack move / delete".

- UX v5-b: export to a GitHub repo (`github.rs`, `web/github_routes.rs`, `web/src/github-export.ts`; `[github]` config). Token = kaihuman sign-in handed to `/github/callback` (process memory only, static in `github.rs`, so no `AppState` field) or `github.token_env`. kaihuman-side worker change still open: `docs/kaihuman-integration.md`. Demo: `DEMO_GITHUB_API=<mock url>`.
- UX v6-a: browser notifications (opt-in; bell button `[data-notify]` + palette "Toggle desktop notifications", permission asked on that click, pref in localStorage `notify`). `live.ts` emits `mail-arrived` per `new_mail`; `web/src/notify.ts` batches 1.5 s, asks `GET /notify/info?thrid=` (`web/notify_routes.rs`: only Screener / Needs answer, unread, newest message not mine; also returns `badge` = unread threads there) and alerts only when the tab is hidden/unfocused; >3 collapse to "N new emails"; click opens the thread. Badge = tab title `(n)` + favicon dot, refreshed on `mail-changed`/`list-stale`. Pure logic `notify-core.ts`. Gap: needs an open tab (no Web Push / service worker).

- UX v6-b: empty states are `web/empty.rs` (`empty::view(view, icon, title, body)`: rings + icon tile, copy from `help.rs`, 1-2 action buttons with keys; facts row lazy-loaded from `GET /empty/facts?view=`: "Inbox zero", counts elsewhere, next snooze wake, last sync; `empty::filtered` offers Clear; `empty::basic` for pane pages). Overview grid `GET /overview` (`web/overview.rs`, `web/src/overview.ts`): Needs answer / Waiting / Feed / Records as `section.quad` with ordinary thread rows (40 per list, unstacked), sidebar entry, `g o`, palette; `[` `]`, Tab / Shift+Tab or Ctrl/⌘+arrows switch quadrant (`list.ts`: `rows()` is scoped to `.quad.focus`, so j/k, e, m, #, x, Enter act there); one column below 1101px or with the preview pane on. "Start here on wide screens" = localStorage `overview-first`, applied in `main.ts` when the window is 1600px or wider and the URL has no hash. New `g` chords (`GOTO` in `islands/actions.ts`, mirrored by `empty::go_key`): `g s/a/w/f/r/e` containers, `g n` Needs you, `g o` Overview; `filters.ts` skips arming on `g f`.
- UX v7-a: bigger UI. Root tokens in `web/src/app.css`: `--fs` 14.5px (was 13.5), `--row` 42px, and `--ui-zoom` (CSS `zoom` on `html`: 1.12 at >=1280px, 1.25 >=1600, 1.45 >=2000, 1.8 >=2800; 1 below, so the 1100px breakpoint and phones are unchanged). Scale everything by changing those tokens, not per-element px.

- UX v7-b: zen mode (`web/src/zen.ts`, `zen.css`; `#app.zen` hides bar, sidebar, hints, list head, filters, empty states; centered rows; "Zen · view · n left" bar; calm "Nothing left" state). `Shift Z` = current list (toggle), `g z` = everything but Done (`GET /zen`, `web/zen.rs`: Screener, Needs answer, Waiting, Feed, Records as ordinary unstacked rows grouped by container, 200 each, deduped). Space / `v` peek (preview pane, zen only), Enter opens the thread, all list keys handle mail, Esc steps back: picks, reader, peek, zen (from `/zen` back to the list you came from). Hash `#zen` / `#zen-<view>` keeps zen on reload (`zenFromHash` / `zenHash` wrap `fromHash` / `toHash` in `main.ts`). `z` stays undo.
- UX v7-c: stack keys (`workflow/mod.rs`): npm scoped packages collapse to `npm:@scope`; `auto_template` stacks machine-sender mail by subject template (`tpl:<domain>:<template>`, kind `auto`, per message, so no "3 similar" threshold; human senders and bulk mail excluded). `smart_rules::migrate_stack_keys` (start) rewrites old `npm:@scope/pkg` stack rules. Details: `docs/workflow-api.md`, "Kinds and keys". Gap: subjects whose words (not numbers/paths) vary stay separate; no CSS touched.

- UX v7-d: two-line rows, CSS, plus the dev `.ref` moved into `.subject` (block `@media (min-width: 721px)` in `web/src/app.css` before the 720px block). `.thread-row` is a 2-row grid, height `--row2` (60px, zen 66px): row 1 = sender, `.line` (subject, with the dev `.ref` inside it), chips (`.meta`), time; row 2 = muted `.snippet` (inside `.line`, a subgrid spanning subject..time columns, so it runs full width under the chips). `.lead` spans both rows, centered. Applies to the list, stack heads/members (collapsed needs-you members too), `.quad` rows, zen rows. Screener rows and phones (<=720px) keep their own layouts.

- UX v8-a: row polish. Two-line rows use fixed tracks (`grid-template-rows: 22px 19px`, `align-items: center`) so sender, subject, chips and time share one center line; lead centered across both. Stack head: count pill `.stack-n` sits inside `.sender` (after `.sender-name`), line 2 = newest member subjects starting under the name (`.stack-head > .line` spans columns 2-5). Label chips `chip-label tinted` carry `--h` = sidebar hue (`label_chip` in `templates.rs`; tint per theme in `app.css`). Zen selection = list tint + short 3px accent mark (no radius, no inset rule). Row snippets go through `templates/snippet.rs::clean` (drops `=====`-style runs, URLs shown as `host/…`); search excerpts are untouched.

## Blocked

Release hook: `scripts/release-pre.sh` (seed) runs in the `publish` job before `hoist release publish
--assets dist`, with `dist/` downloaded and Node 24 ready (setup, builds). It runs with publish rights
(environment `release`, `id-token: write`): treat it like `release.yml`, which agents may not edit; the
guard hook blocks agent writes to both and a change to it needs the owner's approval. Install there with
`--ignore-scripts` (any command in it can request an id token).

Human steps before the first release (`release.yml`, hoist):

- Create the `splice-bot` and `release-pr` environments (Settings → Environments) with Deployment
  branches = Selected → `main` BEFORE moving `SPLICE_BOT_TOKEN` / `HOIST_RELEASE_TOKEN` into them
  (a first run auto-creates an unprotected environment); delete any repository-level copies.
- Remove `publish = false` from each crate to release, add its `[publish]` table to
  `crates/<name>/hoist.toml`, and set a license.
- `hoist apply --area release` (creates the `release` environment), then set the repository
  variable `HOIST_RELEASE` to `enabled`.
- After the first tag: `hoist release bootstrap` locally (first crates.io publish) and a crates.io
  trusted publisher (this repo, `release.yml`, environment `release`) for each crate.
