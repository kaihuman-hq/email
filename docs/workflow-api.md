# Workflow API

Backend for stacks (groups), needs-action, Gmail user labels, spam and smart rules.
Handlers live in `server/src/web/workflow_routes.rs`; markup in
`server/src/web/workflow_templates.rs` (minimal, `wf-` classes and `data-*` hooks, for the
design session to restyle). Storage: `server/src/db/workflow.rs`, `server/src/db/smart_rules.rs`;
logic: `server/src/workflow/`.

## Conventions

- Every route needs the session cookie (same auth as the rest of the app).
- Responses are HTML fragments. Send `Accept: application/json` to get the same data as
  JSON (shapes below).
- Request bodies are forms (`application/x-www-form-urlencoded`), as HTMX sends them.
- Mutations answer with `HX-Trigger: mail-changed` and push SSE `thread_updated` events
  for each changed thread.
- Errors: status code plus `<p class="error">message</p>`. `400` bad input, `404` unknown id,
  `422` invalid smart rule, `502` / `503` / `504` IMAP failure, unavailable or timeout.
- Gmail is the store. Every change is applied to SQLite first, then mirrored to Gmail with
  `UID STORE` (X-GM-LABELS / FLAGS) on All Mail. Archive removes `\Inbox` and every `c/*`
  label (container `done`). Labels are thread-wide: every stored message of the thread
  gets the label. Gmail-side changes flow back via the normal CONDSTORE flag refresh.

## Data shapes

`ThreadInfo` (list rows of every workflow view):

```json
{
  "gm_thrid": 1849, "subject": "Fix (#4)", "snippet": "…", "last_message_at": 1764460800,
  "unread_count": 1, "container": "feed", "kaihuman_ref": null, "suggest_feed": false,
  "group": {"kind": "github", "key": "github:owner/repo", "title": "owner/repo"},
  "needs_action": true,
  "labels": ["OSS", "Work"]
}
```

`group` is `null` for personal mail. `labels` holds user labels only (no `\Inbox`, `c/*`).

`GroupSummary`: `{"key", "kind", "title", "threads", "unread_threads", "needs_action", "latest_at"}`
(`needs_action` = flagged threads in the stack).

`LabelSummary`: `{"name", "threads", "unread_threads"}`.

`SpamRow`: `{"gm_msgid", "gm_thrid", "uid", "uid_validity", "from_addr", "from_name",
"subject", "snippet", "received_at"}`.

`SmartRule`: `{"id", "name", "enabled", "position", "conditions", "actions", "created_at", "updated_at"}`.

`ApplyResult`: `{"dry_run", "matched", "changed", "threads": [gm_thrid, … every match], "sample": [ThreadInfo, … up to 20]}`.

`BulkResult`: `{"threads", "changed": [gm_thrid, …]}`.

## Endpoints

### Stacks

| Method | Path | Input | Output |
|---|---|---|---|
| GET | `/groups` | `?container=` (default: every container except `done`) | `[GroupSummary]`, newest activity first |
| GET | `/groups/threads` | `?key=&container=` | `[ThreadInfo]` of the stack |
| POST | `/groups/action` | `key`, `action` = `archive` \| `read` \| `label` \| `unlabel`, `label` (for label actions), `container` (scope, optional) | `BulkResult` |
| POST | `/groups/move`, `/groups/trash`, `/groups/rule` | whole-stack move / delete, stack rule: see "Stack move / delete" | |
| POST | `/groups/recompute` | none | `{"changed": n}`; regroup stored mail (after config edits) |

Kinds and keys:

- `github`: `github:<owner>/<repo>` from `List-ID: owner/repo <repo.owner.github.com>`; for
  older rows without headers, from a `@github.com` sender and a `[owner/repo]` subject.
- `npm`: for `@npmjs.com` senders, `npm:@<scope>` (title `npm · @scope`) when the subject names
  a scoped package (`@org/pkg`, with or without a version): all packages of a scope are one
  stack; `npm:<package>` from an unscoped `name@1.2.3`; else `npm`. Stack rules on the old
  `npm:@scope/pkg` key are rewritten to `npm:@scope` at start (one rule per scope kept).
- `auto`: `tpl:<domain>:<template>` for machine senders (local part `noreply`, `no-reply`,
  `notifications`, `ci`, `bot`, ... or `Auto-Submitted`) without bulk headers, whose subject
  has a constant part and variable tokens (any word with a digit, `/` or `@`: numbers, ids,
  versions, `org/repo`). Title is the template with `…`, e.g. `Run failed: build …`. Leading
  `Re:`/`Fwd:` ignored. Needs `builtin_groups`. Human senders never match.
- `crates`: `crates:<crate>` (or `crates`) for `@crates.io` senders.
- `bulk`: `domain:<domain>` for other mail with `List-Id`, `List-Unsubscribe` or
  `Precedence: bulk|list|junk` (older rows: threads in `feed`).
- Configured kinds from `[[groups]]` in `config.toml` (see `config.example.toml`).
- Personal mail and my own messages get no stack.

Stacks are set at ingest and recomputed for all threads at every start.

### Dev

Developer notifications in one view. A thread is dev when its stack kind is `github`, `npm`,
`crates` or a built-in dev service (`gitlab`, `circleci`, `travis`, `buildkite`, `renovate`,
`dependabot`, `vercel`, `fly`, `cloudflare` (build / deploy mail only), `netlify`, `docsrs`,
`sentry`, `codecov`, `sonarcloud`, `snyk`, `readthedocs`, `render`, `railway`, `heroku`), when
a `[[groups]]` rule with `dev = true` matched (its kind counts), or when the sender matches
`[dev] extra_senders` (`*@ci.example.com` = address glob, `example.org` = domain and subdomains;
these get stack `dev:<domain>`). The pattern list is `server/src/workflow/dev.rs`; services
stack per project when the subject / header names one (`circleci:owner/repo`,
`gitlab:group/project`, `vercel:team/project`, `sentry:project`), else per service.

| Method | Path | Input | Output |
|---|---|---|---|
| GET | `/dev` | none | `{"stacks": [GroupSummary], "threads": [ThreadInfo]}`: dev threads not in `done`; stacks and threads needs-you first, then newest. HTML: the stacked list. `404` when `[dev] enabled = false` |
| POST | `/threads/{id}/dev` | none | `BulkResult`; moves the thread to Dev by hand |

Config `[dev]`: `enabled` (default true), `label` (default `Dev`), `extra_senders` (default none).

Storage: `threads.dev` (migration 006): `1` detected (recomputed with the stacks at every
start and by `POST /groups/recompute`), `2` moved by hand (never touched by recompute).
Smart-rule action `{"type": "move_to_dev"}` does the same as the route.

Gmail mirror: dev threads carry the user label `[dev] label` (`SetLabels`, whole thread). It is
added when a new live message of a dev thread arrives and the thread does not have the label
yet, and on a manual move / `move_to_dev` unless already present. Backfill and recompute only
set the flag and never touch IMAP, so older dev mail is labelled lazily with its next message
(or by moving it). Removing the label in Gmail does not remove the thread from Dev.

### Needs action

| Method | Path | Input | Output |
|---|---|---|---|
| GET | `/needs-action` | none | `[ThreadInfo]`, flagged and not `done` |
| POST | `/threads/{id}/needs-action` | `value` = `true` \| `false` | `ThreadInfo` (row fragment) |

Set at ingest for GitHub mail whose `X-GitHub-Reason` is in
`[workflow] needs_action_reasons` (default `review_requested`, `assign`, `mention`,
`team_mention`, `security_alert`), or whose body matches `needs_action_body` (default
"requested your review", "review requested", "requested changes"). It is never cleared
automatically. The flag is local only (no Gmail label).

### Labels

| Method | Path | Input | Output |
|---|---|---|---|
| GET | `/labels` | none | `[LabelSummary]` (Gmail labels and labels on stored threads) |
| POST | `/labels/refresh` | none | `[LabelSummary]` after an IMAP `LIST` |
| GET | `/labels/threads` | `?label=` | `[ThreadInfo]` |
| GET | `/threads/{id}/labels` | none | `{"gm_thrid", "labels": [..], "available": [..]}` |
| POST | `/threads/{id}/labels` | `label`, `op` = `add` (default) \| `remove` | same as GET |

The label list is read with `LIST "" "*"` at every connect. Names are decoded from modified
UTF-7. Skipped: `INBOX`, `[Gmail]/…`, special-use mailboxes, `\Noselect`, and the
container labels `c` / `c/*`. Adding a label that Gmail does not know creates it first
(`CREATE`). System labels (`\Starred`) and `c/*` are refused with `400`.

### Spam

| Method | Path | Input | Output |
|---|---|---|---|
| GET | `/spam` | none | `[SpamRow]` (last snapshot, newest first) |
| POST | `/spam/refresh` | none | `[SpamRow]` after fetching the newest `[workflow] spam_limit` (100) messages of `\Junk` |
| POST | `/spam/{gm_msgid}/not-spam` | none | `[SpamRow]`; message moved to INBOX (normal sync then ingests and triages it) |
| POST | `/spam/{gm_msgid}/delete` | none | `[SpamRow]`; message moved to Trash (Gmail purges it after 30 days) |

Spam is a separate snapshot table. It is never mixed into containers, stacks or search.
An action fails with `502` when the spam mailbox changed (UIDVALIDITY); refresh first.

### Move

| Method | Path | Input | Output |
|---|---|---|---|
| POST | `/threads/{id}/container` | `container`, `always` (optional: `1` explicit, `0` = no rule) | note "Moved to Feed · new mail from a@b.c goes there" (stack: "· new mail in <title> goes there"; explicit: "· always for a@b.c") (JSON: `{"gm_thrid", "container", "previous", "rule": {"kind": "sender"\|"stack", "pattern"\|"id","key","name","title", "created", "previous"} \| null, "blocked"?}`); explicit `always=1`: `409` when the sender is blocked |
| POST | `/rules` | `pattern`, `container` (sorting containers) | note; saves an allow rule (undo of a replaced one); `409` on a blocked pattern |

- Implicit rule: a move to `needs-answer`, `feed` or `paper-trail` WITHOUT `always` (or `always` not
  `0/false/off/no`) saves a rule so later mail follows the move: the thread's stack rule
  (`group_key` set; same upsert as `POST /groups/move`, `kind: "stack"`, undo `DELETE
  /smart-rules/{id}` when `created` else `POST /groups/rule`), else the sender rule (`kind: "sender"`).
  It never fails the move: own-only threads give `rule: null`; a blocked sender gives `rule: null`
  and `blocked: <pattern>`. Done / waiting / screener / trash / spam / todo make no rule.
  Explicit `always=1` keeps the sender rule and the `400` / `409` errors.
- IMAP refresh: a `c/*` label echo (CHANGEDSINCE) does not move threads that still have a queued
  `SetLabels`, so a local move made while the fetch was in flight is not reverted.
- `always=1` also saves an allow sender rule (`sender_rules`, the same table the Screener
  writes) for the thread's newest sender who is not one of my identities, so later mail
  from that address is routed to `container` at ingest. Only for `needs-answer`, `feed`
  and `paper-trail` (`400` otherwise: Done would hide new mail, Waiting is per
  conversation, Screener means "no rule"); `400` when the thread has only my own mail.
- An existing allow rule for the address is replaced; `created` says whether this request
  made a new one, `rule.previous` names the replaced rule's container. A block rule is never
  replaced: `409` and nothing moves; the UI then moves plainly and says the sender is
  blocked. Undo in the UI waits for the move requests, moves back, deletes a created rule
  (`DELETE /rules/{pattern}`) and restores a replaced one (`POST /rules`). The toast names
  the pattern the server saved.
- Move picker (`m`, row button, selection bar): `1`–`6` pick a target (sidebar order),
  `Tab` toggles "always from <sender>", `Shift+Enter` moves with it.

### Delete

| Method | Path | Input | Output |
|---|---|---|---|
| POST | `/threads/{id}/trash` | none | note "Conversation deleted" (JSON: `{"gm_thrid", "trashed": true}`) |
| POST | `/threads/{id}/untrash` | none | note "Delete undone" (JSON: `{"gm_thrid", "trashed": false}`); `409` once moved to Gmail's Trash |

- Trash sets `threads.trashed_at` (migration 010). A trashed thread is hidden at once from
  every list and count: containers, sidebar counts, screener, needs-you, label views and
  label counts, stacks, search, smart-rule apply and AI triage.
- After the undo window (`[workflow] trash_delay_secs`, default 10 s; the UI's undo toast
  lives 8 s) a task moves the thread's stored messages out of All Mail into the `\Trash`
  special-use mailbox (`ImapCommand::MoveOut { dest: MoveDest::Trash }`, a `UID MOVE` of the
  UIDs still present in the thread, checked with `UID FETCH (X-GM-THRID)`; vanished or
  reused UIDs are skipped). On success the moved (claimed) messages are deleted locally;
  with none left the thread goes too (labels, FTS rows, AI cache and invites cascade). A
  message ingested after the claim keeps the thread, visible again (still hidden and left
  for the sweep when reported as spam). Sync never re-ingests moved messages, as it only
  fetches UIDs above its cursor. Gmail purges Trash after 30 days.
- New mail from someone else on a deleted thread un-trashes it (and drops a pending commit),
  like Gmail's reply-to-trash behaviour; a reported-spam thread stays hidden.
- A failed or offline move keeps the thread trashed (and undoable); a sweeper retries due
  threads 15 s after start and then every minute. It stops early only when IMAP is offline;
  a per-thread failure does not block the threads after it.
- Undo in the UI is sent only after the delete / spam / move requests have settled.
- `trash_committed` marks threads handed to Gmail; untrash answers `409` for them.
- Report spam (below) takes the same path with `MoveDest::Junk`.

### Bulk actions

Handlers in `server/src/web/bulk_routes.rs`. The selection bar sends one request per picked
thread (in parallel, like move and delete); undo sends the inverse for exactly those threads.

| Method | Path | Input | Output |
|---|---|---|---|
| POST | `/threads/{id}/read` | `value` = `true` \| `false`, `uid` (repeatable, optional) | note "Marked read" (JSON: `{"gm_thrid", "read", "changed": [uid, …]}`) |
| POST | `/threads/{id}/spam` | none | note "Reported as spam" (JSON: `{"gm_thrid", "spam": true}`); undo is `/threads/{id}/untrash` |

- `value=true` marks every message read and queues `SetFlags +\Seen` for the UIDs that
  changed; `value=false` marks the newest message unread (`-\Seen` on its UID), as Gmail
  does. With `uid` given, `value=false` marks exactly those messages of the thread unread:
  the UI's undo of a mark read passes the `changed` list it got back. `changed` is empty
  when nothing changed (no IMAP command then).
- Report spam hides the thread at once like delete (`threads.trashed_at`) and records
  `threads.trash_dest = 'junk'` (migration 011); after the undo window it is moved to the
  `\Junk` mailbox (`ImapCommand::MoveOut { dest: MoveDest::Junk }`) and deleted locally.
  `untrash` undoes it within the window (and forgets the destination); `409` afterwards.
- Export: the bar's Export button (and palette "Export selected") only dispatches
  `window` event `bulk-export` with `detail.ids` = picked thread ids (strings).
- Keys: `x` toggle, `Shift+↓/↑` or `Shift+J/K` extend from the cursor, Shift+click range,
  `*` / `Ctrl/⌘+A` select all in the list (again: none), `Esc` clears; `e` Done, `m` Move,
  `l` Label, `Shift+I` read (a stack head with nothing picked: whole stack), `Shift+U`
  unread, `#` delete, `!` spam.

### Quick filters

Every thread list takes `?f=` with comma-separated tokens: `/containers/{name}` (not the
Screener), `/view/needs-action`, `/view/label?label=` (`/search` takes `f` only for old links: its
tokens become query operators, see "Search"). Parsing and SQL live in
`server/src/db/filters.rs` (`Filters::parse`, `ListFilter::sql`); the fragment is ANDed into
the list query before `LIMIT`, so a filter never misses rows beyond the first page.

| Token | Meaning |
|---|---|
| `unread` | `unread_count > 0` |
| `read` | `unread_count = 0` |
| `attach` | a message of the thread has an attachment |
| `known` | a sender of the thread is someone I have sent mail to (To / Cc of my messages) or matches an allow sender rule (`a@b.c` or `@domain`) |
| `old` | last message older than 14 days |
| `day` | last message within 24 hours |
| `needs` | flagged "needs you" |

- Tokens combine with AND. Unknown tokens are ignored. `unread`/`read` and `old`/`day`
  exclude each other: the later token wins, and turning one chip on turns its partner off.
- The fragment renders a chip row under the list header (`server/src/web/filter_templates.rs`,
  `nav.filters[data-filters][data-base]`, chips `button.fchip[data-f][aria-pressed]` whose
  `hx-get` is the list URL with that token switched, plus a Clear chip when any is on). The
  header count reads `12 of 240` while filtered; an empty filtered list says "Nothing
  matches these filters" with a clear button. Search counts are capped at one page.
- Client (`web/src/filters.ts`): chord `f` then `u`/`r`/`a`/`k`/`o`/`t`/`n` (`x` or `0`
  clears); the address bar mirrors the list (`#feed?f=unread,attach`, `#needs-you?f=day`,
  `#label?label=Work&f=known`, `#search?q=x&f=attach`) and a reload restores it; the last
  filters per view are kept in `sessionStorage` and re-applied when the view is opened again
  without `f`. Live refreshes reuse the current list URL, filters included.


| Method | Path | Input | Output |
|---|---|---|---|
| GET | `/smart-rules` | none | `[SmartRule]` in evaluation order |
| GET | `/smart-rules?thread=<id>` | none | "Create rule from this email": `{thread, sender, candidates:[{id,label,group,checked,condition}], actions}` (JSON), or the page with the editor open and the same object in `data-from-mail`; `404` for an unknown / trashed thread |
| POST | `/smart-rules` | `name`, `enabled` (default true), `conditions` (JSON), `actions` (JSON) | `SmartRule`, `201` |
| GET | `/smart-rules/{id}` | none | `SmartRule` |
| POST or PUT | `/smart-rules/{id}` | same as create | `SmartRule` |
| DELETE | `/smart-rules/{id}` | none | remaining `[SmartRule]` |
| POST | `/smart-rules/{id}/enabled` | `value` = `true` \| `false` | `SmartRule` |
| POST | `/smart-rules/{id}/position` | `position` (1-based) | reordered `[SmartRule]` |
| POST | `/smart-rules/dry-run` | `conditions` (and optional `actions`), unsaved | `ApplyResult` (count only; same matcher and thread set as apply and new-mail ingest: `CompiledRule::matches`) |
| POST | `/smart-rules/{id}/apply` | `dry_run` = `true` to only count | `ApplyResult`; applies to stored mail and mirrors to Gmail |

Candidates (`workflow::smart::mail_candidates`, facts from `smart_rules::mail_facts`: the newest message not sent by me): `from` (checked), `domain`, `subject-is` / `subject-has` (group `subject`, prefixes `Re:` / `Fwd:` / `AW:` ... stripped; `subject-has` is a regex of the stable words when tokens vary (`smart::subject_template`: words with digits, `/` or `@` become `…`, e.g. "Build #1041 passed for web/app" -> label `Subject matches “Build … passed for …”`, regex `Build\s+\S.*?\s+passed\s+for\s+\S.*?$`), else `contains` the stripped subject), `list-id`, `to` (my address), `stack`; empty data is skipped. Only `from` starts checked; `actions` = Add label with an empty label + Archive (the editor keeps Create disabled until a label is set). Test: `server/tests/rule_from_mail.rs`.

`conditions`:

```json
{"match": "all", "conditions": [
  {"field": "from", "op": "contains", "value": "@news.com"},
  {"field": "header", "header": "X-Mailer", "op": "regex", "value": "^Mailchimp"},
  {"field": "subject", "op": "contains", "value": "invoice", "negate": true}
]}
```

- `match`: `all` (default) or `any`.
- `field`: `from` (address or display name), `to` (any To/Cc), `subject`, `list_id`,
  `header` (needs `header`), `group_key`, `has_label` (any user label of the thread).
- `op`: `contains` (default), `equals`, `regex`. All are case-insensitive.
- `negate`: optional, inverts the condition.

`actions`, applied in order (later actions win):

```json
[{"type": "add_label", "label": "News"}, {"type": "remove_label", "label": "Inbox-ish"},
 {"type": "archive"}, {"type": "move", "container": "paper-trail"},
 {"type": "mark_read"}, {"type": "set_needs_action", "value": true}, {"type": "move_to_dev"}]
```

`move` takes a container name: `screener`, `needs-answer`, `waiting`, `feed`, `paper-trail`,
`done`. `archive` is `move` to `done`. The `paper-trail` container is shown to users as "Records" (copy lives in `server/src/web/help.rs`).

Evaluation:

- At ingest, after sender rules and triage, for new live messages not sent by me. Backfill
  and deep search never run smart rules. Every enabled matching rule applies, in
  `position` order.
- Apply to existing mail evaluates each thread's newest message not sent by me (or its
  newest message when all are mine), with the thread's labels and stack.
- A rule needs a name, at least one condition and one action. Regexes must compile, and
  labels must be user labels.

### Sender rules

`server/src/web/rules_routes.rs`, markup `rules_templates.rs`; storage `server/src/db/rules.rs`. HTML only.

| Method | Path | Input | Output |
|---|---|---|---|
| GET | `/rules` | `?q=` (substring of pattern or a sender display name), `&domain=` (exact), `&decision=allow\|block`, `&group=domain` | Rules page. With `HX-Target: rules-body` only the list part (search box keeps focus; the UI debounces 250 ms). `400` on a bad decision |
| POST | `/rules/bulk` | repeated `pattern`, `action=set\|delete`; for `set`: `decision=allow\|block`, optional `target` container (allow only; default: the rule's own, `needs-answer` after a block). Optional echo fields `q`, `domain`, `filter`, `group` | Refreshed page + `HX-Trigger: mail-changed`; `400` without patterns / bad action. Unknown patterns are skipped. `set` re-routes screener threads the rules cover (same as `POST /screener/decide`) |
| DELETE | `/rules/{pattern}` | none | Refreshed page; `404` if unknown |

Keys: `/` focuses the rules search box while the view is open.

### Plain-words smart rules (client only)

`web/src/local-ai/rule.ts` (schema, prompt, pure `normalize`), glue in `local-ai/ui.ts`. Chrome's Prompt
API turns a description into a draft rule on the device; the draft only fills the editor (with the live
dry-run count) and is saved through the normal `POST /smart-rules`. Hidden when the API is unavailable.

## Storage (migration 004)

- `messages.headers_json`: top-level headers (lowercase names, unfolded, capped 512 chars
  each and 8 KiB total; transport headers such as `Received` and `DKIM-Signature` dropped).
- `threads.group_kind`, `group_key`, `group_title`, `needs_action`; `threads.dev` (006).
- `gmail_labels(name)`, `thread_labels(gm_thrid, label)` (derived from message labels).
- `smart_rules(id, name, enabled, position, conditions_json, actions_json, …)`.
- `spam_messages`: the spam snapshot.
- Repair `workflow_backfill_v1` runs once at startup. It fills `thread_labels` and
  `needs_action` for rows stored before 004.

IMAP commands added: `SetLabels` (generalizes the old `SetContainer`; creates missing
labels), `ListLabels`, `FetchSpam`, `Spam` (`not-spam` / `delete`), `MoveOut` (thread to
`\Trash` / `\Junk`, migration 010).

## Contacts

`GET /contacts/suggest?q=<text>` (auth as other routes) → `[{"name","email"}]`, up to 8, best first: substring match on name/address from cached messages; addresses you sent to weigh 5x over mere appearances, recency breaks ties; your own identities are excluded. Empty `q` returns `[]`.

## Export

Handlers: `server/src/web/export_routes.rs`; renderers in `server/src/export/` (Markdown, hand-rolled
STORE zip, CSV). Session cookie required. Responses are streamed downloads
(`Content-Disposition: attachment`), one thread / CSV chunk per poll.

| Method | Path | Input | Output |
|---|---|---|---|
| POST | `/export/threads` | form `ids` (comma-separated gm_thrid), `format=zip` (default) or `combined` | `application/zip` (one `<subject-slug>-<thrid>.md` per thread) or `text/markdown` (threads separated by `---`) |
| GET | `/export/threads` | `?view=container:<name>` / `group:<key>` / `label:<name>` / `needs-action`, `&format=` | same, for the threads of that list |
| GET | `/export/contacts.csv` | `?kind=senders` / `recipients` / `all` (default) | `text/csv`, columns `address,name,count,last_date` (ISO date) |

Markdown: `# subject`, then per message `From`, `To`, `Cc`, `Date` (ISO, UTC) and the plain-text body
(tag-stripped HTML when no text body is stored). Attachment names are not stored, only a flag.
At most 500 threads per export, else `400`; unknown ids are skipped; none found yields an empty archive.
CSV: own identities excluded, RFC 4180 quoting, cells starting with `= + - @` get a leading `'`.
UI: `web/src/export.ts`, palette "Export …" entries, and a `bulk-export` CustomEvent
(`detail: {ids, format?}`, default zip) on `window` or `document`.
### Export to GitHub

`POST /export/github` commits the same Markdown into a repository folder (one file per
conversation, or `format=combined`); `GET /github/{status,repos,branches}` feed the dialog.
Token handling, the kaihuman sign-in and all routes: `docs/kaihuman-integration.md`.

## Thread state (snooze, reminders, mute, set aside)

Handlers: `server/src/web/state_routes.rs`; storage: `server/src/db/thread_state.rs` (migration
007 adds `threads.snoozed_until`, `snooze_prev`, `remind_at`, `remind_set_at`, `muted`,
`pinned`); timers: `server/src/workflow/timers.rs`. Same conventions as above. Every mutation
answers with the thread's state (`ThreadState` JSON, or the chips fragment) and
`HX-Trigger: mail-changed`. Times are absolute unix seconds (the browser turns "tomorrow 8:00"
into one); `0` clears. Unknown thread: `404`; bad time or boolean: `400`.

| Method | Path | Input | Effect |
|---|---|---|---|
| GET | `/threads/{id}/state` | none | `{"snoozed_until","snooze_prev","remind_at","remind_set_at","muted","pinned"}`; fragment = chips (empty when nothing is set) |
| POST | `/threads/{id}/snooze` | `until` (future; `0` = unsnooze) | remembers the container (`needs-answer` when already `done`), moves to `done`, adds label `Snoozed` |
| POST | `/threads/{id}/unsnooze` | none | wakes now: label removed, back to the old container (only if still in `done`), not flagged |
| POST | `/threads/{id}/remind` | `at` (future; `0` clears) | local follow-up reminder, no Gmail change |
| POST | `/threads/{id}/mute` | `value` = `true` \| `false` | label `Muted`; muting also moves to `done` and marks read |
| POST | `/threads/{id}/pin` | `value` = `true` \| `false` | set aside; mirrors Gmail's star: `\Flagged` on the newest message |
| GET | `/view/snoozed` | none | threads with a snooze, soonest wake first |
| GET | `/view/set-aside` | none | pinned threads from every container, newest first |

Reply form (`POST /send`): optional `remind_days` (1 to 365; the form offers 1, 3, 7) sets a
reminder at now + days when `thread` is set.

Rules:

- Timer (every 30 s, `workflow::timers::tick`): a snooze that ended behaves like `unsnooze`
  and also sets `needs_action` (only when the thread is still in `done` and so comes back; if
  it was moved meanwhile only the snooze is cleared). A due reminder first wakes a snooze on the
  thread, then moves it to `needs-answer` and flags it, unless a message from a non-own address arrived after
  the reminder was set; the reminder is cleared either way.
- Ingest (`thread_state::on_new_message`, live mail only): a message from someone else clears
  the reminder, and the snooze when triage left the thread outside `done` (label `Snoozed`
  removed); a thread that stays in `done` (blocked sender, archive rule) keeps its snooze. On a muted
  thread it is archived again and marked read, with no needs-action. Own messages change nothing.
- Gmail mirror: container moves and the `Snoozed` / `Muted` labels go through
  `ImapCommand::SetLabels`, the star and `\Seen` through `SetFlags`.

## To do (v14-d)

Personal follow-ups parked out of the lists. Truth is the Gmail user label `To do`
(`thread_state::TODO_LABEL`, in `thread_labels`), so a label set in Gmail lists the thread too.
Migration 016 adds `threads.todo_prev` (container a put-back returns to). Handlers:
`web/state_routes.rs`, `web/move_routes.rs`, `web/routes.rs::apply_container`.
Ingest marks live own mail addressed only to my own addresses as a to-do (`todo_prev` = needs-answer); not on backfill.

| Method | Path | Input | Effect |
|---|---|---|---|
| POST | `/threads/{id}/todo` | `value` = `true` \| `false`; optional `prev` (container to remember when `true`, e.g. undo of a completion; ignored when already a to-do) | `true`: remember container (`needs-answer` when already `done`), move to `done`, add label `To do`; `false`: label removed, back to `todo_prev` (only if still in `done`). Answers `ThreadState` JSON (`todo`, `todo_prev` fields) or chips |
| POST | `/threads/{id}/container` | `container=todo` | pseudo container: same as `/todo value=true`; JSON `{gm_thrid, container:"done", previous, rule:null}` |
| GET | `/view/todos` | none | threads with the label, newest first; rows carry `data-container="todo"` |

Rules:

- Any explicit move (`apply_container`, incl. Done after "send and done") ends the to-do: Done =
  complete (label removed, stays in Done), another container = leave To do there.
- Ingest: mail from someone else keeps the to-do; if triage moved the thread out of `done` it goes
  back, unread (top of the view, counted in the sidebar badge). Own mail changes nothing.
- Sidebar "To do": unread to-dos, else total. Keys `t` (add / put back), `g t`, hash `#todos`.

## Compose extras and unsubscribe

Handlers: `server/src/web/compose_extra.rs` (markup in `compose_extra_templates.rs`); storage
`db/snippets.rs` (migration 008, table `snippets`), `db/outbox.rs`; unsubscribe logic in
`server/src/unsubscribe.rs`. Browser side: `web/src/islands/compose-extra.ts`, `web/src/when.ts`.

| Method | Path | Input | Output |
|---|---|---|---|
| POST | `/send` | existing fields plus optional `send_at` (unix seconds) | Within the 10 s undo window or past: the usual undo toast. Later: a "Scheduled for" toast (no undo); more than 365 days ahead is `400` |
| GET | `/outbox/scheduled` | none | Pane page; JSON `[{"id","to":[…],"subject","send_at"}]` of queued rows beyond the undo window with no failed attempt yet, soonest first |
| POST | `/outbox/{id}/send-now` | none | Sets `send_at = now`; the refreshed list (`{"sent":true}` as JSON); `404` when not queued and in the future |
| DELETE | `/outbox/{id}` | none | Existing cancel; works for scheduled rows until they are due |
| GET | `/snippets` | none | Pane page, or JSON `[{"name","body"}]` sorted by name |
| POST | `/snippets` | `name` (`[a-z0-9_-]{1,32}`, lowercased), `body` (1 byte to 8 KiB) | Upsert; refreshed list; `400` on bad input |
| DELETE | `/snippets/{name}` | none | Refreshed list; `404` unknown |
| GET | `/threads/{id}/unsubscribe` | none | Button fragment, empty when unavailable; JSON `{"method": "one_click" \| "mailto" \| "link" \| null}` plus `host` (one_click / link) or `to`, `subject`, `body` (mailto; body capped at 200 chars) for the confirm step |
| POST | `/threads/{id}/unsubscribe` | none | Acts, then moves the thread to Done (a mailto goes through the outbox with the `UNDO_DELAY_SECS` window). JSON `{"method","url"?}` (`url` only for `link`). `400` no usable header, `404` unknown thread, `502` the sender's server refused or the host is not public |

Notes:

- Send later: `send_at` is computed in the browser (the server does not know the time zone).
  Scheduled rows are ordinary `queued` outbox rows with a far `send_at`; the worker claims them when
  due, and stale-`sending` recovery never touches them. Snippet and scheduled changes answer with
  `HX-Trigger: snippets-changed` / `mail-changed`.
- Unsubscribe reads the newest message not sent by me. Only complete `<…>` entries of
  `List-Unsubscribe` count (stored values are cut at 512 characters). Preference: https
  one-click (needs `List-Unsubscribe-Post: List-Unsubscribe=One-Click`, RFC 8058) > `mailto:`
  > plain https link; `http:` is ignored.
  - one-click: the server POSTs `List-Unsubscribe=One-Click` (form content type), https only,
    no redirects, 10 s timeout. The host must be a public DNS name (no IP literals,
    trailing dot, user info, port other than 443, `localhost`, `.local`, `.internal`, …) and every resolved address must be public; the
    connection is pinned to the vetted addresses (no proxy). NAT64, 6to4, IPv4-compatible,
    site-local, benchmarking and `192.0.0.0/24` addresses count as non-public.
  - mailto: queued through the outbox from the identity the thread was addressed to (immediate).
  - link: the URL is returned; the client opens it in a new tab (`noopener`).

## Stack move / delete

A stack head acts on the WHOLE stack: every thread with that `group_key` (not only the rows the
list rendered). `from` (optional) limits it to one container (the list the head is shown in);
without it, every container but `done` is covered.

| Method | Path | Fields | Result |
|---|---|---|---|
| POST | `/groups/move` | `key`, `to` (container), `from` (optional) | `{key, title, to, threads, moved: [{gm_thrid, previous}], rule}`; `rule` is `{id, name, created, previous}` or `null`. `400` bad container, `404` no such stack |
| POST | `/groups/trash` | `key`, `from` (optional) | `{key, title, threads, ids}`; `404` no such stack |
| POST | `/groups/rule` | `key`, `to` (needs-answer, feed or paper-trail) | the `rule` object above (undo of a changed stack rule) |

- Move mirrors to Gmail like `POST /threads/{id}/container` (same `Effects` / `thread_move_delta`
  via `apply_bulk`: `c/*` labels, `\Inbox`). Undo = `POST /threads/{id}/container` per `moved` entry
  with its `previous`.
- Rule (sorting targets only: needs-answer, feed, paper-trail, as `always_allowed`): the move also
  upserts ONE smart rule per stack key, `Stack: <title> → <Container>`, condition `group_key equals
  <key>`, action `move`. A second move updates its target (`previous` returned); it is found by that
  shape, so renaming it keeps it. It appears in `/smart-rules` and can be edited, disabled or deleted
  there. No migration: it is an ordinary smart rule. Undo: `created` -> `DELETE /smart-rules/{id}`;
  `previous` -> `POST /groups/rule` with it. Moves to done / waiting / screener create no rule (done
  would hide new mail, waiting is per conversation, screener is the absence of a rule) and leave an
  existing stack rule alone.
- A single-thread move of a stacked thread (`POST /threads/{id}/container`) upserts the same stack
  rule implicitly (see that section).
- Precedence at ingest: the sender rule / screener decides the container first, then smart rules run in
  position order (live mail only, never backfill); a container set by a later rule wins. So a stack
  rule overrides a sender rule (also an allow or block rule) for mail that lands in that stack; the
  stack is the more specific, later choice. Put it earlier in the list to let other smart rules win.
- Delete uses the `/threads/{id}/trash` mechanism per thread (hidden now, Gmail Trash after
  `trash_delay_secs`; undo = `POST /threads/{id}/untrash` per id, `409` once committed). It creates NO
  rule and leaves any stack rule untouched: deleting is a one-off clean-up, silently trashing future
  mail would be destructive, and blocking a sender already exists as an explicit action. Mail that
  arrives later revives a deleted thread, as for single threads.

## Whole-folder bulk

"Done all" / "Delete all" act on every thread of a container under the current quick filters, beyond
the rows the list loaded. `view` is a container except `screener` (`400`).

| Method | Path | Fields | Result |
|---|---|---|---|
| GET | `/view/{view}/bulk` | `f` (quick filters, optional) | `{view, count}`: what "all" would touch (shown in the confirm dialog) |
| POST | `/view/{view}/bulk` | `action` (`done` or `trash`), `f` | `{view, action, threads, moved: [{gm_thrid, previous}], ids}`; `400` bad action / view |

- `done` mirrors like `POST /threads/{id}/container` (`apply_bulk`: `c/*` labels, `\Inbox`); undo =
  `POST /threads/{id}/container` per `moved` entry with its `previous`. On `done` itself it is a no-op.
- `trash` hides the threads and schedules the Gmail Trash like `/threads/{id}/trash`; undo =
  `POST /threads/{id}/untrash` per `ids` (`409` once committed).
- UI: `* a` / Ctrl/⌘ A select all rows (stack members included; overview: the focused quadrant), `* n`
  selects none; the selection bar has "Done all" / "Delete all", the palette "Done all in this list…" /
  "Delete all in this list…". All ask first with the server count, then offer undo (`z`).

## Reply view: mode and quote (v10-a)

`GET /compose?thread={id}&mode=reply|all|forward` (default `reply`): reply view with the mode
switch, the quote choice, a card of the message answered (latest of the thread) and its text in a
collapsed, editable "Quoted text" box. Reply all = sender + To minus own addresses, Cc minus own;
Forward = empty To, `Fwd:` subject (still threaded: In-Reply-To / References as for a reply).

`POST /send` takes, besides the fields above:

| field | meaning |
|-------|---------|
| `mode` | `reply` (default), `all`, `forward`; only `forward` changes the body (forward block) |
| `quote` | `below` (default), `selection`, `none`; ignored for `forward` |
| `quote_body` | quoted text as shown in the form; equal to the original = unedited (the HTML part then keeps the original sanitized HTML), else the plain text replaces it (selection / edits) |
| `tz` | browser offset east of UTC in minutes, for the `On <date>, <who> wrote:` line (default 0 = UTC) |

Body = the user's Markdown (text + rendered HTML), then the quote: text `On …, Name <a@b> wrote:`
+ `> ` lines; HTML `div.gmail_quote` > `div.gmail_attr` + `blockquote.gmail_quote` (Gmail's own
markup, so Gmail collapses it). Forward: `---------- Forwarded message ---------` header block
(From, Date, Subject, To, Cc) and the original; original attachments are not re-sent (a note says
so). A signature goes between the user's part and the quote (`sender/quote.rs::assemble`).
Code: `sender/quote.rs`, `web/compose.rs`, `web/reply_templates.rs`, `web/src/islands/reply*.ts`.

## Signatures

Per sending address (an identity from config). Markdown, at most 2 KiB. Without a saved row an identity uses its config `signature` (both toggles on).

- `GET /signatures`: settings page; with `Accept: application/json` `[{"address","name","body","on_new","on_reply"}]`, one per identity.
- `POST /signatures` (form `address`, `body`, `on_new`, `on_reply`; a checkbox field present = on): upsert, then the same answer as GET and `HX-Trigger: signatures-changed`. 400 for an unknown address or a body over 2 KiB.
- `POST /signatures/preview` (`body`): the HTML fragment as sent.
- Body convention: the composer holds `-- ` (delimiter line, trailing space) followed by the signature, ending at the quoted original or the end. `POST /send` renders that block as `<div class="signature">-- <br>…</div>` in the HTML part; the text part is the body as typed.

## Search (v11-b)

`GET /search?q=` renders results (htmx fragment for `#list`). The query text is the only state:
the chip bar edits it and the address bar mirrors it (`#search?q=…`). Parser:
`server/src/db/search_query.rs` (pure, tested); SQL: `server/src/db/search.rs`; chip bar:
`server/src/web/search_templates.rs`; client: `web/src/search.ts` (+ `search.css`).

- Order: newest first (`threads.last_message_at`). `sort:oldest`, `sort:relevance` (FTS bm25;
  without words it falls back to newest).
- Words are FTS terms ANDed, the last unquoted word prefix-matched; `"quoted phrase"`; `-word`
  excludes a thread when any message has the word.
- Operators (case-insensitive keys; a bad value or unknown key is plain text):

| Operator | Meaning |
|---|---|
| `in:` | `inbox` (every container but Done), `done` / `archive`, a container (`screener`, `needs-answer`, `waiting`, `feed`, `records` / `paper-trail`), `sent` (a message from one of my identities), `trash`, `spam` (locally reported spam; the `/spam` snapshot is not searched), `anywhere`. Several are ORed. Without `in:` trash and spam are excluded |
| `from:` `to:` `cc:` | substring of the address (from: also the name); `me` = my identity addresses |
| `subject:` | substring of the subject (`subject:"two words"`) |
| `label:` | Gmail label, case-insensitive; spaces / `/` may be written as `-` |
| `has:attachment` | a message has an attachment |
| `filename:` | substring of an attachment file name (table `message_attachments`, migration 013, filled at ingest) |
| `is:` | `unread`, `read`, `starred` (set aside), `snoozed`, `muted`, `needs` (needs you), `todo` (label `To do`, same set as the To do view) |
| `newer_than:` `older_than:` | `Nh`, `Nd`, `Nw`, `Nm` (30 d), `Ny` (365 d), against message dates |
| `after:` `before:` | `YYYY-MM-DD` or `YYYY/MM/DD`, UTC midnight; after is inclusive, before exclusive |
| `larger:` `size:` `smaller:` | message size in bytes, or with `K` / `M` / `KB` / `MB` (1024 multiples, any case); `size:` = `larger:` (Gmail); per message, uses `messages.size` (NULL = unknown, never matches). `label:Size/10MB+` / `label:"Size/1MB+"` match the Gmail size labels (thread labels) |
| `sort:` | `newest` (default), `oldest`, `relevance` |

- Message operators (from/to/cc/subject/filename/has/dates/words) must all hold for one message
  of the thread; a negated one (`-from:me`) drops the thread if any message matches. `is:`,
  `label:` and `in:` are thread state. Results are capped at one page (100).
- Chip bar (`nav.filters.sfilters[data-search-q]`): Sort segment (Newest / Oldest / Relevance),
  Unread (`is:unread`), Attachments (`has:attachment`), From me (`from:me`), 7 days / 30 days
  (`newer_than:7d|30d`, exclusive), a "where" picker (`select[name=q]`, option values are the
  edited queries) and Clear (drops sort, `in:` and the chip operators, keeps the rest). Keys:
  `f` then `s` (cycle sort), `u` / `a` / `m` / `7` / `3`, `i` (opens the picker), `x` (clear);
  palette group "Search". The search box shows the edited query after each chip.
- Operator hint under the search box: keys matching the word at the caret, values after `in:`,
  `is:`, `has:`, `sort:`, `newer_than:`, `older_than:`, `from:`, `to:`. Tab completes the first (or
  the highlighted one, ↑/↓), Enter takes a highlighted one, Esc hides.
- Gaps: no `OR` / `{}` / `()` grouping; mail synced before migration 013 has no file names
  until fetched again; dates are UTC (the server has no time zone).
## Notifications and Web Push (v11-c)

- `GET /events`: first frame `event: hello`, data `{"type":"hello","now":<unix>}`; `Cache-Control: no-cache, no-transform`. The client reconnects itself (1-30 s backoff) when the EventSource closes on an HTTP error, and refreshes lists after a reconnect.
- `GET /notify/info?thrid=` honours the scope. Scope `important` (default): Screener / Needs answer; `all`: any non-trashed thread. Always unread and newest message not mine.
- `GET /notify/settings` -> `{"scope":"important"|"all","push":{"enabled":bool,"public_key":"<b64url P-256>","subscriptions":n}}`; `POST /notify/settings` JSON `{"scope"}` or form `scope=` -> `{"scope"}` (400 otherwise).
- `POST /push/subscribe` JSON `PushSubscription.toJSON()` (`{endpoint, keys:{p256dh, auth}}`, https to FCM, Mozilla, Apple or WNS hosts only; push sends never follow redirects) -> `{"subscriptions":n}`; `POST /push/unsubscribe` `{"endpoint"}`.
- `GET /notify/pending?since=<unix>` -> up to 5 notes `[{id, created_at, thrid|null, title, body}]`, newest first, at most 10 min old. The service worker (`/sw.js`) calls it after an empty (payload-less, VAPID-signed) push.
- `POST /notify/test` -> records a test note, pushes it to all subscriptions -> `{"pushed":n,"errors":[...]}`.
- Dispatcher `push::run_dispatcher`: on `new_mail` that passes the filter, stores a note and pushes to every subscription (404/410 removes it, other errors land in `last_error`).


## Sender categories (v14-b)

Plan and category rationale: `docs/plans/v14-b-sender-categories.md`. Storage: table
`sender_categories(pattern, category, set_at)` (migration 015, manual choices only); logic
`server/src/db/categories.rs` (+ heuristics); routes `server/src/web/category_routes.rs`, markup
`category_templates.rs`; client `web/src/categories.ts` (+ `categories-core.ts`, `categories.css`).

Categories (key in the view): `1 finance`, `2 shopping`, `3 travel`, `4 dev` (Work & Dev),
`5 social`, `6 news` (Newsletters), `7 health`, `8 civic` (Gov & Utilities), `9 personal`,
`0 other`. Icons `cat-<id>` in `templates::icon()`.

- Resolution per sender address: manual address > manual `@domain` (then parent domains) >
  auto > none. Auto is pure and computed on read (never during sync): known domain sets
  (suffix match), local-part / domain-word hints, bulk (a message with `List-Unsubscribe`) ->
  `news`, free-mail domain and not bulk -> `personal`. Auto never yields `other`.
- Source shown as "auto" or "set by you"; a manual choice always wins.

| Method | Path | Input | Output |
|---|---|---|---|
| GET | `/categories` | `?cat=` (`<id>`, `none` = uncategorized, `auto` = auto only, `manual`; empty = all), `&q=` (substring of address or name) | View fragment for `#list` (senders: uncategorized, then auto, then set by you, each by count; 30 per page (fix3; v23: 100), then `li.cat-more` (`hx-trigger="intersect once"`) loads `?offset=n` = the next rows + tail only; my identities excluded; v23: was 300 at once). With `HX-Target: cat-body` only the list |
| POST | `/categories/set` | repeated `pattern` (address or `@domain`), `category=<id>\|clear`, echo `cat`, `q` | New list markup + `HX-Trigger: mail-changed`; `400` without patterns, on an unknown category or a free-mail `@domain` |

- Rows: icon-only `span.chip.chip-cat[data-cat]` in `.meta` (title "Finance · auto" / "· set by you").
- Search operator `category:<id>` / `category:none`, negatable: thread has a message from a
  sender resolved to that category.
- View keys: `j`/`k` cursor, `x` pick, `1`-`9`/`0` set the sender (or picked), Shift + digit the
  whole domain, `a` accept the suggestion, `u` clear, Enter = the sender's mail, `/` search.
  Reach it with sidebar "Categories", palette, `g c`, hash `#categories`.

## Invite organizer check

`GET /threads/{id}/invites` cards show the organizer and, when the organizer address differs from the invite message's sender (case-insensitive), a `p.invite-warn` warning. The RSVP reply still goes to the organizer; the card returned by `POST /invites/{msgid}/rsvp` keeps the warning.

## AI data flow and budget

With `[ai] enabled = true` (and the key env var set) the server sends, per model call, the latest 8 messages of one thread (From, To, Date, Subject, text body cut at 6000 chars) plus a fixed instruction to `[ai] base_url` (Anthropic or OpenAI-compatible). No attachments, other threads or credentials leave, except the API key header. Results are cached in `ai_cache` per latest message. Calls run only in the triage worker and on-demand routes, never in sync. `[ai] daily_budget` caps model calls per UTC day, process-wide, in memory (0 or unset = 500); over budget the worker backs off and routes answer 429 "AI daily call budget used up".

## Inbox zero game

Counts only, no mail data. Table `zero_days(day, visits, peak, zero_at, zero_hits)` (migration 018, `db/zero.rs`); switch `app_kv.zero_game` (default on; off = no recording, no chip).

- `POST /zero/tick` form `day=YYYY-MM-DD` (browser local day; 400 when more than 1 day from server UTC): JSON `{on, open, zero, first_today, streak, best, peak}`. `open` = threads in Screener / Needs answer plus flagged mail outside Done (zero = the `empty::load` definition). `first_today` is true once per day, on the first zero. `on=false` returns zeros and records nothing.
- `GET /zero`: page with streak, best, 12-week grid (`data-cell` none / visited / zero / future), on/off form.
- `POST /zero/pref` form `on=0|1|toggle`; returns the page.
- Streak: consecutive visited days that reached zero; days without a row are skipped, a past visited day without zero ends it, today in progress does not.
- Empty-state facts show `Inbox zero · day n` (class `zero-now`); browser `zero.ts` adds the "From 14 to zero" line + ring pulse once per local day (localStorage `zero-shown`). Keys: `g y`; palette "Inbox zero streak", "Toggle inbox-zero game".

## Delete proposals

Learns from deletes and proposes mail to delete; never deletes on its own (v16 WP-B, design `docs/plans/v16-r2.md`).

- History: `trash::commit` writes one `delete_log` row per thread moved to Gmail's Trash (sender, domain, stack key, `List-Id`, category, container, opened, age; no subject or body), just before the local purge. Undone deletes never reach commit; reported spam is not logged. Cap 365 days / 5000 rows. Migration 019.
- Keys, most specific first: `stack:<group_key>`, `from:<addr>`, `list:<list-id>`, `domain:<d>` (no free-mail domains). The first key with `du + do + kr >= 5` (domain 10) decides: `p = (du + 0.5 ig) / (du + do + kr + 0.5 ig + 2)`, +0.05 for list-unsubscribe / automated sender, +0.05 for News / Shopping / Social. Propose when `p >= 0.80`, `du >= 4` and the last delete is at most 90 days old; Finance, Health, Gov & Utilities, Personal need `p >= 0.92`, `du >= 8`. `kr` = stored read threads of the key, `ig` = unread for over 14 days in Feed / Records.
- Never proposed: own mail, a thread with a message of mine, a sender I wrote to, a human sender in Needs answer, read threads, needs-action, set aside, snoozed, reminder, To do, Dev, user label, invite, attachment, Screener / Done, a sender / stack / smart rule that sends to Needs answer or flags, a Keep verdict.
- `GET /containers/{needs-answer|waiting|feed|paper-trail}`: proposed rows leave the list and render in `section.proposed[data-view]` at the bottom ("To be deleted · n", Keep all, Delete all); rows carry `data-proposed=<key>`, chip "9 of 10 deleted unopened · sender", Keep button.
- `GET /view/proposed` (`#proposed`, `g x`): every proposal plus the learned keys (Forget).
- `POST /proposals/trash` form `view=<container|all>&ids=1,2` -> `{trashed:[ids]}`: the server recomputes and trashes only ids that are still proposals in that view (`db::trash::trash` + `trash::schedule`, logged with `via_proposal = 1`). Undo = `POST /threads/{id}/untrash` per id.
- `POST /proposals/keep` `thrid=<id[,id]>` -> `{kept, keys}`: the thread is never proposed again; its proposing key pauses 30 days, for good on the second Keep.
- `POST /proposals/forget` `key=<kind:value>` -> `{key, removed}`: drops the key's verdict and its delete history.
- Keys: `Shift D` delete all proposed (confirm with count), `y` keep the cursor row, `g x` the view; palette "Delete all proposed…", "Keep this mail", "To be deleted".
- Gaps: learning starts at deploy (Gmail Trash is not read); deletes made in Gmail are not learned; no section in overview / zen / search; no in-memory cache yet (no history = no work; keys under 4 unopened deletes skip the kept count).

## Attachment download (v17 WP-1)

`GET /messages/{gm_msgid}/attachments/{n}[?inline=1]`: the n-th downloadable attachment (non-inline,
named; same order as the thread view chips). Bytes come from IMAP on demand (whole message,
25 MB cap), nothing is stored. Headers: `Content-Disposition: attachment; filename="<ascii>";
filename*=UTF-8''<name>` (sanitized), `X-Content-Type-Options: nosniff`, `Cache-Control: private,
no-store`, `Content-Security-Policy: sandbox; default-src 'none'`. Types outside a safe list
(HTML, SVG, XML, JS, ...) are sent as `application/octet-stream`; `inline=1` applies to raster
images and PDF only. Errors: 404 unknown message / index, 413 message over 25 MB, 503 IMAP
offline, 502 / 504 other IMAP failure / timeout.

## Inline images (`cid:`)

`GET /messages/{gm_msgid}/cid/{cid}`: the MIME part whose `Content-ID` (brackets stripped, compared
case-sensitively after percent-decoding) equals `cid`, inline parts included (same whole-message
`FetchRaw` fetch, 25 MB cap, same auth as the attachment route). Only raster images (png, jpeg, gif,
webp, avif, bmp, ico) are served; SVG / HTML / anything else and unknown ids answer 404. Headers:
`nosniff`, `Cache-Control: private, max-age=86400`, `Content-Security-Policy: sandbox; default-src 'none'`.
The message frame (`templates::message_doc`) rewrites `<img src="cid:X">` to this URL and its CSP is
`img-src data: 'self'`; a cid image is neither a blocked remote image nor a tracker.

## Compose attachments (v17 WP-2)

- `POST /uploads?name=<filename>`: raw body, `Content-Type` = file type, hard cap 40 MB, 180 s timeout
  -> `{id, name, size, type}` (name sanitized; empty body 400). `DELETE /uploads/{id}` removes a pending
  upload (404 otherwise). Files live in `outbox_attachments` (migration 021); pending uploads older
  than 2 days are purged on each upload.
- `POST /send` takes `atts` (comma-separated upload ids, each usable once) and `fwd_drop`
  (comma-separated indices of the original's attachments to leave out; `mode=forward` with a thread
  re-fetches the original via IMAP `FetchRaw` and copies the rest). A fetch failure answers with the
  fetch status and queues nothing. Total over the identity provider's limit
  (`ProviderConfig::max_attachment_bytes`: Gmail / Cloudflare 25 MB, Resend / SES 28 MB) -> 413
  "Attachments are X MB; <provider> accepts up to Y MB".
- Outbox: `outbox_id` set on enqueue; `DELETE /outbox/{id}` (undo, or cancel of a scheduled mail)
  releases uploads back to pending and drops forwarded copies; the worker loads the files before
  send / APPEND; rows are deleted when the outbox row becomes `sent` or `failed`.

## Calendar (v18; decisions `docs/plans/v18-r2.md`)

Google Calendar API v3 on `primary`, scope `calendar.events.owned` only; Google is the truth, `cal_events` (migration 022) is a
read cache of expanded instances. Times: instants (UTC seconds) and date strings; the browser buckets days in its own zone;
writes carry wall time + IANA zone. All routes sit behind the session + same-origin middleware; every mutation is `POST`.

| Route | Purpose |
|---|---|
| `GET /calendar` | HTML shell for `#list`; `v` (`day\|week\|month`), `d` (`YYYY-MM-DD`) go into `<section id="calendar" data-view data-date data-writable data-connected>` |
| `GET /calendar/events?from=&to=[&fresh=1]` | `{connected, writable, tz, synced_at, stale, events: [Event]}`; `from`/`to` = UTC seconds, range <= 100 days; months older than 60 s are served at once with `stale:true` and refreshed (`fresh=1` waits) |
| `GET /calendar/events/{id}` | one `Event` incl. `rrule` (lazy master fetch) |
| `POST /calendar/events` | create: `EventInput` + `notify` -> `Event` |
| `POST /calendar/events/{id}` | update: partial `EventInput` + `etag`, `scope: this\|following\|all` (default `this`), `notify` -> `Event` |
| `POST /calendar/events/{id}/delete` | `{etag, scope, notify}` -> `{ok:true}` |
| `POST /calendar/events/{id}/rsvp` | `{answer: accepted\|declined\|tentative, scope: this\|all}` -> `Event` |
| `GET /calendar/connect` | OAuth start (full session + step-up); 302 to Google, PKCE S256, `state` HMAC (session-bound, 10 min, single use) |
| `GET /calendar/oauth/callback` | checks `state`, granted scope must contain `SCOPE`, stores sealed refresh token, 302 `/#calendar` |
| `POST /calendar/disconnect` | step-up; revoke at Google, delete account row and cache |
| `GET /agenda?tzo=<minutes>` | sidebar fragment (HTML); `tzo` = `Date.getTimezoneOffset()` (local = UTC - tzo min, clamped to +-840, missing or garbage = 0): local "today" and day buckets |

Ids match `[A-Za-z0-9_]{1,1024}`. A write emits SSE `cal-changed` (open tabs refetch). Limits: summary 1 KiB, description 8 KiB,
attendees 100.

### Behavior (final)

- Source order, best first: connected account (read + write through the cache) > secret iCal feed (`GOOGLE_CALENDAR_ICAL_URL`,
  read-only, v15 recurrence limits) > legacy refresh token (`GOOGLE_REFRESH_TOKEN`, read-only for the app: no write scope).
- `GET /calendar/events`: one cache window = a UTC month padded by a day; a window older than 60 s is served at once with
  `stale:true` and refreshed in the background; `fresh=1` refetches every month window in the range and waits.
- Writes call Google first, then upsert the answer (single events) or drop the touched windows (series); `notify` false (default)
  sends no mails (`sendUpdates=none`), true sends updates to guests. RSVP sends updates to the organizer. A write emits SSE
  `cal-changed` (`UiEvent::CalChanged`); open calendar views refetch.
- `scope: following` is two Google calls (not atomic). If the second fails the first is rolled back; when the rollback fails too
  the error is 502 `google` with `reason: rollback_failed` (the series may be cut at the instance; a refetch shows the truth).
- Agenda: `GET /agenda?tzo=` reads `cal_events` (through the same store, so the cache fills; today 00:00 local for
  `[calendar] days` days) when an account is connected, else the feed / legacy read. The `<aside class="agenda" data-today>`
  lists days as links `href="#calendar?v=day&d=YYYY-MM-DD"`; an event link carries `data-ev=<id>` (cache path). Cancelled and
  declined events are left out; an all-day event is shown under its start day (ongoing ones under today). The browser adds
  `tzo` in an `htmx:configRequest` listener (`web/src/agenda.ts`; the CSP forbids `hx-vals="js:..."`).
- Invite cards (`GET /threads/{id}/invites`) get a "Show in calendar" link `href="#calendar?v=day&d=<invite date>"` with
  `data-ical-uid=<UID>` (by date: the invite's start as displayed).
- Help (`?`): the "Calendar" column is rendered from `help::CALENDAR_KEYS` into `index.html` (`<div data-calendar-keys>` marker).

### `Event` (JSON, = `cal_events` columns)

```text
id            string   instance id (recurring: `<master>_<start>`)
etag          string
recurring_id  string|null  master id when the event is an instance of a series
ical_uid      string
all_day       bool
start_ts end_ts  int   UTC seconds (all-day: the dates at 00:00 UTC; end exclusive)
start_date end_date  string|null  YYYY-MM-DD, all-day only (end exclusive); the browser uses these for all-day
tz            string   IANA zone of the event ("" = display zone)
status        confirmed|tentative|cancelled
summary location description  string   description = plain text (tags stripped), render with textContent
html_link meet_link  string  "" or https URL on google.com / meet.google.com
organizer     string   address
is_organizer  bool
my_status     ""|needsAction|accepted|declined|tentative   "" = not a guest
attendees     [{email, name, status, optional, me}]   status as my_status
rrule         [string]  master `recurrence` lines; only set by GET /calendar/events/{id}, [] in lists
color         string   "" or hue 0-359 as decimal string (client falls back to a hash of ical_uid)
```

### `EventInput` (create / partial update)

```text
summary      string
start end    {"local":"2026-12-15T10:00","tz":"Europe/Berlin"}  |  {"date":"2026-12-15"}   (all-day end exclusive; both the same shape)
location description  string
attendees    [email]      on update: the full new list
rrule        [string]     e.g. ["RRULE:FREQ=WEEKLY;BYDAY=TU"]; [] = not repeating
meet         bool         add a Google Meet link
```

`local` matches `^\d{4}-\d\d-\d\dT\d\d:\d\d(:\d\d)?$` (no offset); `tz` matches `[A-Za-z_+\-/]{1,64}`. Body extras: `notify`
(bool, absent = false -> `sendUpdates=none`, true -> `all`), `etag` (sent as `If-Match`), `scope`.
Scope: `this` patches the instance; `all` patches the master (time changes as a delta on its start / end); `following` patches the
master `UNTIL` = instance start - 1 s, then inserts a new series from the instance (delete: first call only; two calls, on
failure the old RRULE is restored).

### Errors (`{"error": "<code>", "message"?: short}`)

- 400 `invalid` (bad shape, zone, local time, id, end <= start, limits, bad address).
- 409 `read_only` (feed-only or legacy token without write scope), `changed` (Google 412; month refetched, client shows "Changed
  elsewhere, reloaded"), `not_connected`.
- 502 `google` (short `reason` code such as `rateLimitExceeded`; never an upstream body, URL or token).
- `GET /calendar/events` while not connected: 200 `{connected:false, writable:false, events:[]}`; feed-only: `connected:false,
  writable:false` with the feed's events.

### Contract for the browser packages (WP-B views, WP-C editing)

Fixture: `web/src/calendar/fixture.json` = `{"tz","now","events":[Event]}`; WP-B/WP-C develop and test against it.

- DOM: root `section#calendar[data-view][data-date][data-writable][data-connected]`; event blocks / chips `[data-ev=<id>]`
  (one element per day piece of a split event, all with the same id); day columns (day, week) and month cells
  `[data-day=YYYY-MM-DD]`; day columns set row height through CSS variable `--cal-hour` (44px); all-day band `[data-allday]`;
  selection `.sel`; ghost block `.ghost`.
- `CustomEvent`s dispatched on `#calendar` (bubbling): `cal-select` `{id}`; `cal-open` `{id}` (popover / double click);
  `cal-slot` `{day, minutes}` (click or drag start on empty space; `minutes` = minutes since local midnight, 15-min snap, month:
  `null`); `cal-changed` (store has new data; re-render).
- `store` (`web/src/calendar/store.ts`): `get(from, to)`, `refresh(fresh?)`, `apply(op)` = optimistic change of the in-memory
  events (`op = {kind:'create'|'update'|'delete', id, event?, patch?}`), `revert(op)` = restore the previous state (also used for
  undo). Rolling back on a failed call uses `revert`; on `changed` the store refetches the month.

## Invite rows

`POST /threads/{thrid}/rsvp`, form `answer=accepted|tentative|declined|remove`. Answers the invite in the thread's newest message
(the one the list row shows).

- Path: when Google Calendar is connected and the invite's UID is cached (`cal_events`), the event's RSVP is set in Google (`via: "calendar"`, stored locally too); otherwise (or when Google fails) a REPLY is queued in the outbox (`via: "outbox"`, `outbox_id`).
- `remove` (cancelled invites): deletes the cached calendar event (`via: "calendar"`); 400 when the event is not in the connected calendar.
- Response: `{ok, via, answer, label, outbox_id?}`, `label` = Going / Maybe / Not going (Removed). Unknown answer 400, no invite in the thread 404.
- Row markup: `.chip-invite[data-kind=invite|update|cancelled|reply][data-rsvp]` and `.rsvp-row[data-msgid][data-uid][data-cal-id?]` with `button.rsvp[data-answer]` (`aria-pressed` = current answer) or `button.rsvp[data-act-rsvp=remove]`. Keys Shift Y / T / N act on the cursor row.

## Scale tables (v20 WP-A)

No new routes; storage behind existing ones (migration 023, `db/stats.rs`).

- `sender_stats(addr, n, bulk, name, last_at)`: `n` = stored messages from the address (trashed included; readers subtract trashed threads), `bulk` = any with `List-Unsubscribe`, `name` = `MAX(from_name)`. Feeds row sender counts / activity rings, row category chips, `/categories`.
- `contacts(email, name, name_at, sent, recv, last_at)`: `sent` = To / Cc appearances in my mail, `recv` = everything else (sender, To / Cc of other mail). `GET /contacts/suggest` ranks prefix matches (address or name word) first, then `sent * 5 + recv`, then `last_at`; own addresses excluded. `sent > 0` = "known" (quick filter `known`, delete proposals' "wrote to").
- Upkeep: triggers on `messages`; `stats::rebuild` runs at start when `app_kv` `stats_v` != `stats::VERSION` or the own addresses changed (`stats_me`), in batches of 5000 messages. Bump `VERSION` to force a rebuild.
- `GET /search`: same results and order as before; phase 1 picks the page's thread ids (date order, or `bm25` for `sort:relevance`; operator-only queries start from `threads` with `EXISTS`), phase 2 the best message and `snippet()` per thread.

## Sync problems

Gmail mutations (label / flag STOREs: moves, read / unread, labels, smart-rule effects, container labels of new mail) are rows of
the durable table `imap_queue` (migration 024) until Gmail answers OK; nothing is lost when the IMAP channel is full, the
connection drops or the process restarts. The worker merges due rows with equal add / remove sets into one UID-set STORE per sign
(`db::imap_queue::merge_queue`; per-thread order kept). A tagged NO / BAD backs the row off (`30 s * 4^tries`: 2 min, 8 min,
32 min, 2 h 8 min) and parks it after 5 tries (`last_error` kept). Request / reply commands (APPEND, MOVE, FETCH, LIST, search)
stay on the channel.

`GET /sync/problems`: pane page, or JSON with `Accept: application/json`:
`{count, queued, problems: [{id, gm_thrid, subject, kind: "labels"|"flags", uids, add, remove, tries, last_error, created_at}]}`
(`count` = parked rows; `queued` = all rows not yet sent; `uids` = number of messages).

`POST /sync/problems`, form `id=<row id>|all`, `action=retry|drop`: `retry` gives the row a fresh try budget and wakes the
worker; `drop` deletes it (the local change stays, Gmail keeps its labels). Answers like the GET plus `HX-Trigger: mail-changed`.
Errors: 400 bad id / action, 404 unknown row id. Sidebar count (WP-D): `db::imap_queue::count_parked`.

SSE: a client whose `/events` stream fell behind (broadcast `Lagged`) gets `event: resync` (`data: {}`) and should reload the
list, sidebar and open thread.

## List paging, fold, Parked (v20 WP-D)

- `GET /containers/{c}`, `GET /view/needs-action`, `GET /view/label?label=`, `GET /search?q=`: `?offset=n` (n > 0) returns rows only (`li` items) plus, while more exist, a tail `li.more[hx-get][hx-trigger=revealed][hx-swap=outerHTML]` with `data-next`. Page size 100. `?limit=n` (offset 0, 100..1000) renders the first page with n raw rows (list refresh). `f` quick filters carry over into the tail URL. Head: `100 of 2,431` while more rows remain; `ul#threads[data-loaded]` = raw rows loaded.
- Keyset tails (fix WP-1): containers, needs-action and label lists order by `last_message_at DESC, gm_thrid DESC`; their tail is `?after=<last_message_at>.<gm_thrid>&n=<rows loaded>` (cursor = last raw row of the page; `n` only feeds `data-next`). The next page starts strictly after the cursor, so own removals (also those that keep the thread, e.g. To do / snooze from Done), undo and new mail never skip or repeat a row. A malformed `after` is `400`. `?offset=n` still works (old clients; `after` + `offset` = offset from the cursor). Search keeps `offset` (rank depends on time and ladder step): the client steps back by the rows removed since the refresh and drops rows of the answer already on screen or removed (`more-core.ts::freshRows`).
- Container pages never split a stack: a stack sits on the page of its newest thread; older members beyond the window are pulled in, and rows whose stack key appeared on an earlier page (keyset: any thread at or before the cursor) are dropped. Needs-action, label and search lists are unstacked.
- Stack tails and new mail (fix2 keys): a container tail also carries `&asof=<highest messages.id when page 1 was read>`. "Earlier" threads are then judged by their newest message with `id <= asof`, so mail that arrived after page 1 (a new thread in a stack, new mail on an old member) does not make a stack look already shown; its older members come with the tail (the new head may follow them). No `asof` = now (old clients, offset tails).
- `GET /threads/{id}`: threads of 4+ messages render read messages except the last as `li.message.folded` (`data-i`, header line, `button.fold-line`, frame in `template.fold-tpl` with `data-srcdoc`, no `srcdoc`). Unread messages and the last one are never folded. The unread state is read before the thread is marked read.
- `GET /sidebar`: group `div.parked` (`a[data-parked=aside|snoozed|scheduled]`, plus `failed` / `sync` only when their counts are non-zero). Counts: `thread_state::parked_counts`.
- Roles: `ul#threads[role=listbox][tabindex=0]`, rows `li[role=option][id][aria-selected]`.

## Client speed and recovery (v20 WP-C)

- `GET /threads/{id}?prefetch=1` (HX-Request): the thread fragment without marking it read (no `\Seen`). A
  normal HX GET still marks read. Opening a prefetched copy sends `POST /threads/{id}/read` (`value=true`)
  only when the row was unread.
- The thread fragment inlines the invite, state and unsubscribe slots (`div.invites`, `div.state-slot`,
  `div.unsub-slot`, filled in the handler from the slot routes in-process). `GET /threads/{id}/invites|state|unsubscribe`
  stay for refreshes after an action. Only `div.ai-slot` still loads lazily (`hx-trigger="load"`).
- Browser: thread cache 8 entries / 60 s (`thread-cache.ts`), dropped on an SSE event or an own write for the
  id; prefetch 120 ms after the cursor rests (cursor, previous and next thread row) and after a 150 ms row
  hover, off with `saveData`. List cache: last HTML per list URL, 6 entries, never search; a view change
  paints it, the answer is morphed in.
- Own writes (`send`, moves, deletes, stack move / delete) retry 3 times (0.5 / 1.5 / 4 s) on no answer or
  502-504, never on 4xx. Success: `mail-changed` now, `list-stale` after 4 s without another action; SSE
  `thread_updated` echoes of ids written in the last 3 s do not refetch. Failure: the list is re-fetched at
  once (rows return) and a sticky toast (`#sticky-root`) offers Retry (re-sends the failed POSTs).
- A failed list / thread GET renders `.load-error` with a focused Retry; `#app.offline` while `/events` has been
  down for more than 5 s. SSE `resync` (WP-B) clears both caches and refreshes.
- Reader auto-advance: `e`, `w`, `#`, `h`, `m` (after the pick), `t` open the next row (`pref:advance` =
  `next` default / `previous` / `list`); last row -> list. `]` / `[` = Done and next / previous. `pref:keys` =
  `off` turns single-key shortcuts off.
- No compression layer: Cloudflare already serves fragments `br` and assets with `ETag` + `no-cache` (checked
  with `curl -I` on 2026-12-08).

## Settings (v20 WP-E)

Preferences live in `app_kv['prefs']` (JSON object, `db/prefs.rs`); defaults fill gaps, unknown stored
keys are ignored. All routes need a session; `POST` goes through the usual request guard.

- `GET /prefs.json` -> `{advance, zoom, start, keys, preview, theme}` (strings).
- `POST /settings` (JSON, partial, e.g. `{"zoom":"1.15"}`) -> the merged prefs. Unknown names are
  ignored; a known name with a value outside its list -> `400`, nothing written.
- `GET /settings` -> HTML page (list view, `#settings`, `g p`, palette, sidebar) with one `select[data-pref]` per pref.

| pref | values (first = default) |
|---|---|
| `advance` | `next`, `previous`, `list` (after Done / Delete in the reader; read by WP-C) |
| `zoom` | `auto`, `1`, `1.15`, `1.34`, `1.66` (`html[data-zoom]` overrides `--ui-zoom`) |
| `start` | `needs-answer`, `overview`, `zen` (sets the hash when the URL has none) |
| `keys` | `on`, `off` (off: single-letter keys stop; Ctrl/⌘ keys and Esc stay) |
| `preview` | `off`, `on` |
| `theme` | `auto`, `light`, `dark` |

Browser: `web/src/settings.ts` fetches `/prefs.json` at boot and mirrors each value to localStorage
`pref:<name>` (`theme-init.js` reads `pref:zoom` / `pref:keys` before first paint; `<html data-keys>`).
Old keys `theme`, `preview`, `overview-first` move to the server once (`pref:migrated`).

Send checks (`send-core.ts`, `islands/send-check.ts`, on `htmx:confirm` of `#compose`): an address
without `@` or with a space blocks (field marked `.field-bad`); a body (before signature / quote)
with attach / anbei / Anhang and no file, or an empty subject, opens one dialog (Enter = send anyway,
Esc = back to the body). `manifest.webmanifest` + `icon-192/512.png` make the app installable.

## Sync gaps (v21 WP-E)

- IMAP bounds (`imap/sync.rs::Timing`, `bounded`): connect + TLS + login 30 s, any command 60 s, body
  FETCH chunk and APPEND 300 s (fetch: per round trip / 32 MB batch). Expiry = connection error (`io::ErrorKind::TimedOut`): the session is
  dropped and the worker reconnects; `imap_queue` rows stay; a waiting request (search, spam, fetch raw,
  APPEND) gets `IMAP_OFFLINE`.
- Queue insert failure: `queue_imap` / `push_ops` (inside the caller's transaction) fail with `503`
  ("Could not queue the Gmail change; nothing was changed. Retry."); no channel fallback. Rolled back:
  container move, labels / stack / dev bulk, mark read / unread, to-do, snooze / mute / set aside, smart-rule
  apply; timers retry on the next tick. Opening a thread still renders when its mark-read row cannot be
  queued (logged). Worker `absorb` failures run in memory and count in "Sync problems"
  (`imap_queue::count_problems`) until they are accepted, refused or dropped.
- Flags supersede: an accepted flags row drops older parked flags rows on a subset of its UIDs that touch
  the same flags.
- Sent copy (migration 025: `outbox.append_tries`, `append_next_at`): APPEND backoff 30 s * 2^(n-1), cap
  1 h; after 12 tries the row stays `sent_unarchived` and is listed under "Send failed" as "Sent, but not
  filed in Gmail". `POST /outbox/{id}/refile` (Retry) resets the tries and runs the APPEND retry at
  once (the answer waits up to 2.5 s for it, then it goes on in the background; v23). The mail is never sent again. `count_failed` includes these rows.
- Failed send keeps its files (`outbox_attachments`) until `DELETE /outbox/{id}/failed` (Discard), which
  deletes them. `GET /outbox/{id}/resend` (Edit and resend) renders compose with from, to, cc, bcc,
  subject, body and chips of the failed row's files (nothing copied on open); a failed reply keeps its thread
  (`quote=none`). `POST /send` with `resend=<id>` moves those files onto the new row and deletes the failed row
  in the same transaction (409 when it was already resent or discarded). A copy of the failed row is kept
  in `app_kv` `resend_of:<new id>`; `DELETE /outbox/{new id}` (Undo) puts the failed row and its files back.
- Backfill marker: `app_kv['backfill']` = `{"done":bool,"stored":n}`, written at backfill start, per
  chunk and at the end (`sync::read_backfill`); a normal delta start writes nothing (absent = ready).
- Demo: `DEMO_MOCK=1 DEMO_SEND_FAILED=1` seeds one failed send with a file and one not-filed row.

## Search quality (v21 WP-C)

Changes to "Search" above (`db/search.rs`, `db/search_query.rs`, `web/search_extra.rs`):
- Order: text query without `sort:` = `best`: `bm25(messages_fts, 4, 4, 6, 1)` (from_name, from_addr, subject, body; per thread the best message) times `1 + 1/(1 + age_days/30)`; ties newest first. Operator-only queries are newest first. `sort:newest` / `sort:oldest` are date order; `relevance` and `rank` are aliases of `best`. Chip bar and `f s` cycle Best, Newest, Oldest.
- Variants (words, not phrases): `ae/oe/ue` also match `a/o/u`, `ä/ö/ü` also `ae/oe/ue`, `ß` and `ss` match each other (the tokenizer already drops diacritics).
- `OR` (upper case, unquoted) joins neighbouring clauses (`a OR b`, `from:x OR from:y`; `Cond::Any`). A lone, leading, trailing or negated-neighbour `OR` is text.
- Ladder (`search::search_ladder`, `Ladder { hits, step }`), on an empty step: 1 all words in one message, last word prefix; 2 all words anywhere in the thread; 3 every word a prefix; 4 any word, ranked by words matched then recency (each word's newest 3000 messages). Steps 2-4 show `p.search-notice[data-step]` "No exact match. Showing looser matches." Not done: typo tolerance (`invocie` still 0).
- Highlight: `snippet()` markers `\x01 \x02` are replaced by `<mark>` after escaping; hit words in the subject and sender spans are wrapped (`search_templates::mark_row`).
- `GET /search/recent` (`ul.recent-q`, 8 distinct, newest first; empty body when none), `POST /search/recent` form `q` (trimmed, at most 200 chars, moved to the front) -> 204. Stored in `app_kv['recent_q']`. Same session + origin guard as other routes (no client token).
- `GET /search?gmail=1&q=`: `ImapCommand::SearchRaw` (`X-GM-RAW`; non-ASCII as `CHARSET UTF-8 X-GM-RAW {n+}`, at most 4096 bytes), 10 s timeout; thread ids shown as ordinary rows, ids not stored locally counted in a line; error block with Retry. Chord `f g`.

## Search fixes (fix WP-3)

Changes to "Search quality" above (`db/search.rs`, `db/search_compound.rs`, `db/search_suggest.rs`; no migration, no index growth: `messages_fts_data` stays 23.2 MB at 150k messages):
- Compounds, step 1: two adjacent plain words (letters, 3+, queries of at most 4 words) also match as one word, joined or with a joining `s`, as a prefix: `Kunden Nummer` finds `Kundennummer` (`(... AND ...) OR ("kundennummer"* OR "kundensnummer"*)`).
- Compounds, step 3: a word of 8+ letters that is two indexed words (each 4+ letters; longest head first; a trailing joining `s` of the head is dropped) also matches as both prefixes in one message: `Steuerbescheid` finds `Steuer ... Bescheid`, `Abrechnungszahlung` finds `Abrechnung ... Zahlung`. Checked with one FTS lookup per part, only when steps 1 and 2 are empty. Not done: a suffix (`Nummer` does not find `Kundennummer`), three-part words.
- Ladder steps 2 and 4 order by relevance like step 1: per word the best `bm25` in the thread (among that word's newest 10000 / 3000 matches), summed, times the recency factor; step 4 still puts more matched words first. `sort:newest` / `sort:oldest` keep date order.
- `best` ranks the newest 10000 matching messages (`RANK_CAP`); when they give fewer threads than the page needs and more messages match, all matches are ranked. Very common words (low IDF) rank almost the same, so the top page barely moves. The best message per thread is now read with `+rowid IN` (bm25 only for the page's messages).
- "Did you mean" also for mixed letters and digits (5+ characters, 2+ letters; one edit at most): `inv0ice` -> `invoice`, `order12354` -> `order12345`. Pure numbers get nothing.
- Bench (`bench_db`, 60k threads, release, cloud box): two common words 172 -> 52 ms, ladder miss 64 -> 45 ms, Best (8%) 21 -> 15 ms.

## Search fixes (fix2)

Closes the search gaps left by fix WP-3 (`db/search.rs`, `db/search_compound.rs`, `db/search_snap.rs`, `db/vocab_words.rs`; migration 032):
- Paging: `GET /search?q=` ranks up to 200 thread ids (more when `limit` asks) once and keeps them in process memory (`search_snap`: 16 snapshots, 30 min, key = 16 hex chars). The tail is `li.more` with `hx-get="/search?q=<q>&snap=<key>&n=<position>"`: rows `n .. n+100` of that ranking, re-checked against the query's thread conditions (a trashed thread drops out). New mail and own removals never repeat or skip a row; new mail shows on the next refresh. An unknown or expired key (restart, other query) ranks again and answers with a new key. A ranking cut at its size grows on demand (ids not in it yet and not newer than the snapshot are appended; a different ladder step ends it). `?offset=` still works for old tabs. Client: `more-core.ts::keyset` treats `snap=` tails like keyset tails (no offset step-back, no dedup).
- Inner words (ladder step 3): table `vocab_words` (`rev` = a word of 8-48 letters from subject / body, reversed, `n` = messages) is filled at `threads::upsert_message` (new messages) and, for mail stored before 032, by `vocab_words::backfill` (2000 messages per call, background task at start, `app_kv` `vocab_words_hi` / `vocab_words_at`). A plain word of 4+ letters also matches the 20 most frequent stored words that end in it behind a head of 3+ letters: `Nummer` finds `Kundennummer`, `Hausnummer`. Rows are never removed (a word of deleted mail matches nothing).
- Three-part compounds (step 3): a word that is not two indexed words is tried as a head plus a split tail (`Kocherdeckelwasser` -> `kocher` + `deckel` + `wasser`, each 4+ letters, joining `s` dropped).
- Joins: 2 and 3 adjacent plain words are tried joined (also with a joining `s`) in queries of up to 12 words, steps 1 and 3; only spellings that some indexed word starts with are added (one FTS prefix lookup each), so `bitte die Kunden Nummer heute senden` finds `Kundennummer` and `Wasser Kocher Deckel` finds `Wasserkocherdeckel`.
- `best` is exact: no `RANK_CAP` on step 1/3. Over 10000 matches, `since_bound` takes the `limit`-th score `u` among the newest 2000 matches (an upper bound of the true `limit`-th score) and the lowest possible `bm25` (`-2.2 * sum of the phrases' IDF`, FTS5 k1 = 1.2; phrases with at most 1000 matches are always ranked and left out of the sum). The recency factor a thread needs to beat `u` gives a `last_message_at` cutoff; only messages of threads since then (and of rare phrases) get `bm25`. Unit test `pruned_best_equals_full_ranking`; at 60k threads the top 100 / 500 equal a full ranking. When no useful cutoff exists (all mail old, `u` above the bound) everything is ranked. Ladder steps 2 / 4 keep their per-word caps (10000 / 3000 newest).
- Bench (`bench_db`, 60k threads / 150k messages, release, cloud box, `now` = an hour after the newest mail): one word in 117k messages, exact `best` 68 ms (full ranking 133, old capped and inexact 42); two common words 92 (full 133, capped 50); three 120 (full 132, capped 59); snapshot page 1 (200 ids) 75, tail 20; inner word (`pping`) 43; 6 words with joins 228; `vocab_words` backfill of 150k messages 287 ms (bench words are short; real mail stores more). With `now` two years after all mail (the older bench lines), no cutoff exists and `best` ranks everything: two common words 173 ms (was 50 capped).

## Search fixes (fix3)

Closes the search gaps left by fix2 (`db/search.rs`, `db/search_snap.rs`, `db/search_suggest.rs`, `db/vocab_words.rs`; migration 034):
- Snapshots in SQLite: table `search_snaps` (key, q, now, ranked JSON, cut, at), 24 h after last use, 64 kept. A restart keeps paging the same ranking (no re-rank, repeat or skip). A tail (`snap=<key>&n>0`) whose snapshot is gone answers an empty body with `HX-Trigger: list-stale` (the client refreshes the whole list with `limit` = rows loaded) instead of a new ranking; page 1 with an unknown key ranks anew. `more.ts` no longer dedups `snap=` tails (offset tails keep the guard).
- Ladder step 2 is exact: the threads that hold every word, then `bm25` for those threads' messages only (no newest-10000 cap). Step 4 is exact: no newest-3000 cap; words in more than half of all messages (FTS5 clamps their IDF to ~0, so they only inflate the matched-word count) are dropped while a rarer word is left (all common: the rarest stays); one word left and no message conditions = that word's `best` ranking (cutoffs below).
- Exact `best` without a date cutoff (`top_bound`, used when the newest thread is older than ~4 months or `since_bound` finds no cutoff): the `L` = max(2000, 20 x page size) best messages by `bm25` straight from the index, then threads; when the page's last (`limit`-th) thread scores strictly better than `r_L * f_max` (worst read message times the newest thread's recency factor), no unseen thread can reach the page, so the page is exact; else everything is ranked (one round: scores that are flat at the 2000th rarely decide in a larger read). The best message per thread is carried to the page (no second pass).
- Inner words: `vocab_words` stores words of 7+ letters (3-letter head + 4-letter tail; was 8+); migration 034 empties the table and the start-up backfill rebuilds it once.
- Typo step (ladder step 5, before step 4): plain words that match nothing and are one edit (as written, not a cut stem) from an index word (`search_suggest::one_edit`, `messages_vocab`) are replaced and steps 1-3 run again. The page shows `p.search-notice.search-fixed[data-step=5]` "No match for the words as typed. Showing results for <s>invocie</s> → <strong data-fixed>invoice</strong>." and highlights the corrected words. "Did you mean" stays for zero results (two edits).
- Bench (`bench_db`, 60k threads, release, cloud box; this box varies up to 2x between runs, numbers are min of 5 from an isolated run): one word in 117k messages, all mail old: phase 1 77-89 ms, with the page ~90-100 (full ranking 120-135; the `bm25` pass over every match alone is 60-65 ms, so 80 is near the floor); two words 80-87 ms phase 1; 8% word (12k matches) 34 ms; ladder miss `invoice zzz` (now exact) ~100-120 (was 57 capped); 6 words with joins ~250-330 (was 287 capped).

## Today and first run (v21 WP-B)

- `GET /today?tzo=<getTimezoneOffset>` → list fragment. Local day = `[start, start+86400)` from `tzo` (clamped ±840). Sections in order: Agenda (events of the day from `calendar::store::events`, links `#calendar?v=day&d=`; absent without events), Needs you, To do, Due today (reminders `remind_at` and snoozes `snoozed_until` inside the day, row note `wakes HH:MM` / `reminder HH:MM`, shown as `span.chip.chip-due`, the first chip of `.meta`), Replies you owe (zero round 3: Needs answer, newest message from a person, no notice kind, no stack, older than 3 days, note `N days`), No answer yet (Waiting, newest message from one of my addresses older than 3 days, or any Waiting thread quiet for 14 days; oldest first, note `N days`), Problems (failed sends, parked sync rows; links). Empty sections are not rendered; all empty → ordinary empty state "Nothing needs you today". Each thread appears once (first matching section). Thread sections are `section.quad[data-quad=needs|todo|due|owed|stale]`, rows are ordinary unstacked rows; cap 20, "All N" opens the full view.
- First run: `app_kv['backfill'] = {"done":false,"stored":n}` (absent or `done:true` = ready). While not ready: empty list states (any HTML response with `div.empty.empty-rich`) get title "Getting your mail", "n messages so far…" and a five-line container guide; `/empty/facts` shows "Getting your mail · n messages so far" and never "Inbox zero"; `POST /zero/tick` returns `on:false` and records nothing.
- Pref `start` accepts `today`.

## Phone and load (v21 WP-D)

First list: `public/theme-init.js` (render-blocking, in `<head>`) computes the start list URL
(`__bootUrl`: hash, else `pref:start`, else `/overview` with `overview-first` at 1600px+, else
`/containers/needs-answer`; plus this tab's remembered `f`, sessionStorage `list-filters`) and starts
`GET <list>` and `GET /sidebar` with `HX-Request: true` (only on `/`; `#zen-*` hashes drop the prefix).
The promises sit on `window.__boot = { url, list, sidebar }`. `main.ts` uses them when the boot URL
names the same list (ignoring `f`, `boot-core.ts::sameList`): it removes `hx-trigger="load"` from
`#list` and the `load` part of `#sidebar`, and swaps the answers in with `htmx.swap` (same events as
a normal swap). A boot request that fails, redirects or is not a 200 is made again the normal way
(`htmx.ajax`), so a 401 still goes to `/login`. `boot-core.ts::startUrl` is the TypeScript twin of
`__bootUrl`; `boot-core.test.ts` runs the shipped function and compares both.

Chunks: dynamic imports are built to `assets/c/[name]-[hash].js|css`: `calendar` (grid, editor,
keys + CSS; `calendar/view.ts` is the small loader: first `#calendar` in the DOM, `#calendar` hash,
or a palette command) and `local-ai` (on idle after the first paint, only when `Summarizer`,
`LanguageModel` or `Rewriter` exists). `Cache-Control`: `/assets/c/*` =
`public, max-age=31536000, immutable` (`_headers` and `routes::static_asset` via
`web::asset_cache_control`); every other embedded asset = `no-cache` (entry names stay fixed).

Row actions: list rows (list, stack heads and members, quads, zen) carry no `.row-actions`; invite rows
with an overlay set keep the server overlay. The shell has `<template id="row-actions">` (six buttons,
`span.set-mail`); `row-actions.ts::ensureActions(row)` clones it into a row on `pointerover` (mouse
only), when `motion.ts` hands `.hover` to a row, and after a settle for the hovered row. Disabled
states and titles come from `data-container` (Done in Done, Waiting in Waiting; " stack" on heads).
The pick-box check is a CSS mask (`span.pick-box` is empty).

## Flow edges: after send, Screener keys, label picker, cursor (v21 WP-A)

`POST /send` takes `after=stay|done|waiting` (missing = `stay`; any other value = 400, nothing
stored). With a `thread`, `done` / `waiting` move the thread in the same transaction as the outbox
insert, including its `imap_queue` label row (then `Wake`); a new mail ignores it, a thread already
there does not move. The old container is kept in `app_kv` `after_send:<outbox id>` =
`{"thrid":N,"prev":"needs-answer"}`; `DELETE /outbox/{id}` (undo) moves the thread back (label row
again) and drops the key. Pref `after_send` (`done` default, `waiting`, `stay`) in `/prefs.json` and
`/settings`. Client (`islands/composer.ts`): a hidden `after` field on replies set from the pref;
Ctrl/⌘ Enter follows it, Ctrl/⌘ Shift D / L force Done / Waiting (not W: Ctrl+Shift+W closes the browser window); a forward sends `stay` and focuses To; the footer names it
(`[data-after-note]`). On success `sent.ts` drops the row and opens the next one by `pref:advance`
instead of reopening the thread; undo restores the form and refreshes the list.

Screener (`screener.ts::decide`): `y` allow (with the row's selected target), `b` block; picked rows
use the bulk form. `e` / `w` / `m` there only toast "Decide first". Label picker (`label-core.ts`):
exact, prefix, substring, then "Create label" (first only with no match; hidden until the label list
has loaded). Cursor rule (`cursor-core.ts`): after any removal the next visible row in document order,
else the previous, else none; a refresh that dropped the cursor row uses the order before it; no cursor
= row 1; `z` puts the cursor on the restored row. Keys: `keymap.ts` is the table the help dialog and
hint bar are rendered from (`help.ts`); `keymap.test.ts` fails on a key in `keys.ts`, `fold.ts`,
`filters.ts`, `more.ts`, `zen.ts`, `composer.ts` or `GOTO` that the table lacks.

## Drafts (v22 WP-C)

Drafts follow the user to other devices. The browser keeps writing localStorage first
(`draft:new`, `draft:<thrid>`, `draft:resend:<id>`; works offline) and syncs a copy to the server.
Table `drafts` (migration 026): `key` = the localStorage key without `draft:`, `body`, `fields`
(JSON: `to`, `cc`, `bcc`, `subject`, `mode`, `from`, `atts`), `updated_at` (the writer's clock, ms). Cap 256 KB
(body + fields) per draft, 200 rows (oldest `updated_at` dropped). Auth and the request guard as
on every route.

- `GET /drafts/{key}`: `{key, body, fields, updated_at}`; 204 (no body) when none (v23; was 404).
- `PUT /drafts/{key}` with JSON `{body, fields, updated_at}`: 204. An `updated_at` older than the
  stored one: 409 with the stored draft (nothing written). 413 over the cap, 400 for a bad key
  (`[A-Za-z0-9:_-]{1,80}`) or non-object `fields`.
- `DELETE /drafts/{key}`: 204 (also when none).

Client (`islands/drafts.ts`, pure rules in `draft-core.ts`): local save after 400 ms, server `PUT`
2 s after the last edit and at once (`keepalive`) when the page is hidden with an unsent edit. On
open the local copy fills the form at once, then `GET` decides (`reconcile`): a newer server copy
replaces the text only when nothing was typed since the open ("Draft from another device ·
Use mine · Discard"); a local copy that the server accepted once (`sv`) but that is gone there
(sent or discarded elsewhere) is dropped; a newer or never-synced local copy is pushed. A
successful `/send` and Discard send `DELETE`; an undone send saves the form again. `send` in
`compose.rs` does not touch drafts.

Undo send with `z`: while a "Sending… n s" toast counts down, `z` cancels the newest send (same as
its Undo button, `undoLastSend` in `islands/undo-toast.tsx`); afterwards `z` is the list undo.

### Revisions, files, Gmail Drafts, resend files (fix WP-2, migration 028)

- `rev`: every accepted `PUT` bumps `drafts.rev`. `PUT` body `{body, fields, updated_at, rev}`
  names the rev the edit started from (0 = new): another stored rev = 409 with the stored draft
  (`{key, body, fields, updated_at, rev, atts}`); without `rev` the old clock rule applies.
  Success = 200 `{"rev": n}` (was 204). `GET` adds `rev` and `atts`. Client: two devices on the
  same rev, the later write (or an open that finds a newer rev with unsynced edits here) shows
  "Draft changed on another device · Use theirs / Keep mine" (`p[data-draft-conflict]`,
  `[data-use-theirs]` / `[data-keep-mine]`; Keep mine = `PUT` based on the shown rev). Same text
  on both sides is taken silently. An event that changed nothing (blur `change`) does not re-save.
- Files: `fields.atts` = comma upload ids (`POST /uploads`), `fields.from` = sending address.
  `PUT` marks those pending uploads `outbox_attachments.draft_key = key` (kept past the 2-day
  purge while the draft exists), unlisted ones are let go. `DELETE` and the 200-row cap delete
  the pending uploads the draft held; files already on a queued mail stay. `GET` lists the still
  held files `atts: [{id, name, size, type}]`; `islands/attachments.ts` rebuilds the chips
  (`draft-atts` event / `form.dataset.draftAtts`) and reports its files in
  `input[name=atts]` `data-meta`.
- Gmail Drafts (export, app -> Gmail): the IMAP worker's `run_drafts` pass (after `run_queue`)
  APPENDs each draft whose `rev` is not yet mirrored and that has been quiet for 30 s to the
  Drafts box (special-use `\Drafts`, fallback `[Gmail]/Drafts`) with `(\Draft \Seen)`, From =
  `fields.from` identity, replies with In-Reply-To / References (`imap/draft_mime.rs`). Table
  `gmail_drafts` (key, Message-ID, synced rev, tries, next_at); the replaced copy, and the copy of
  a sent / discarded / capped draft (`gmail_drafts::forget`), goes to `gmail_drafts_trash` and is
  found by `HEADER Message-ID` and labelled `\Trash`. NO / BAD back off 30 s * 4^n, parked after
  5 tries (retried daily); connection errors reconnect. Never on the send path. Ingest never
  stores `\Draft` messages as threads (`sync::is_draft`).
  - Files: the uploads a draft holds (`fields.atts`, in that order) go into the copy as
    attachments; over the provider's sending cap (25 MB Gmail) none are mirrored, the text is.
  - Emptied draft (no text, recipients, subject or files; `gmail_drafts::retire_emptied`, after
    the quiet period): not exported, its copy is trashed, the `drafts` row stays.
  - Gone in Gmail (sent or deleted there): at most every `Timing::draft_check` (300 s) the worker
    looks up up to 20 mirrored copies (`HEADER Message-ID <id> DRAFT`; skipped: trash list, queued
    `draft:` job). None found: `gmail_drafts::vanished` drops the local draft and its held uploads
    when `rev == synced_rev` (no trash queued), else keeps it and exports it again as a new copy.
  - Wake: `PUT` / `DELETE /drafts/{key}` send `ImapCommand::Wake` (`try_send`); IDLE ends and the
    worker waits for `gmail_drafts::next_due_at` (no polling). `Timing::draft_quiet` = 30 s.
  - Import (Gmail -> app, live mail only, `imap/draft_import.rs`): every copy starts with
    `X-Kaihuman-Draft: <key>`; a `\Draft` message with that header, or whose Message-ID is in
    `gmail_drafts` / its trash / a queued `draft:` row, is ours and skipped. Any other becomes
    the draft of the thread it replies to (In-Reply-To / References match a stored Message-ID,
    else Gmail's thread id if known; `fields.mode = reply`) or `new`: to, cc, bcc, subject, text
    part. Written only when the key has no draft or its draft is unchanged since the last mirror
    (`drafts.rev == gmail_drafts.synced_rev`); local edits are never overwritten (logged). It
    counts as mirrored until edited here (`gmail_drafts.origin = 'gmail'`, `gm_msgid`, migration
    031). Gmail keeps a draft's Message-ID across re-saves (new UID / X-GM-MSGID): a re-save is
    re-imported while the local draft is unchanged; only the generated Message-IDs of exported
    copies count as ours. The `new` slot is never replaced by a different Gmail draft (only by
    a re-save of the same one, or when it is empty); the later one is skipped. The mirror's
    file cap is min(provider cap, 25 MB). fix3 lifts the old gaps (scan before the first
    sync, attachments, more `new` slots, UI events): see "Drafts, keys, paging (fix3)".
- Resend files: `GET /outbox/{id}/resend` renders each file of the failed mail with a remove
  button (`li[data-resend-file]`, `[data-resend-remove]`); removed ids go in `resend_drop`
  (comma). `POST /send` moves only the kept files; removed ones stay on the failed row's id so an
  undo brings them back, and are deleted once that resend is no longer queued.
- Live reload: an update / `resync` of the open thread no longer skips or drops an inline reply:
  the form is taken out before the swap and put into the new `#reply-slot` (text, focus, caret;
  `reply-slot-core::reloadKeeps`, `live.ts::reloadOpen`). A pane composer still blocks it.
- Undo of a send-and-Done whose thread is no longer open reopens the reply as the full editor
  (`composer.ts::fullEditor`: context card, text and files carried).

"Did you mean" (migration 027, `messages_vocab` = `fts5vocab(messages_fts, 'row')`,
`db/search_suggest.rs`): when the search ladder finds nothing, each plain word that matches no
message is compared with index terms (porter stems) of the same first letter: edit distance <= 2
(<= 1 up to 4 letters; a stem may drop up to 3 trailing letters, more than one costs an edit),
nearest first, then most messages. The stem is shown as the word found in a message holding it.
The results head shows `p.search-suggest` "Did you mean <query>?" (`a[data-suggest]`, `hx-get`
the corrected search).

## Server loose ends (v23 WP-B)

- `GET /drafts/{key}` without a draft: 204, no body (was 404).
- `GET /zen`: 60 rows per container (was 200); a group with more ends in `li.more`
  (`hx-trigger="intersect once"`, inside the group's `ul`) -> `GET /zen?c=<container>&after=<cursor>&n=<loaded>`
  (keyset since fix WP-1; old `&offset=n` still works) = rows + next tail only (`400` for `done`, an
  unknown container or a bad cursor). `Shift G` loads every group's tails (fix WP-1).
- `DELETE /outbox/{id}/failed` (Discard) also undoes the after-send move (`app_kv`
  `after_send:<id>`, `compose::undo_after_send`, same guard as undo send: only while the thread is
  still where the send put it).
- Gmail star: `sync::apply_flag_changes` pins a thread when a changed message carries `\Flagged`
  (superseded by fix WP-4 below).
- `/settings` has no inline handler (CSP `script-src 'self'`).

## Key remap (fix WP-4)

One key table: `web/src/keymap.json` (rows `{id, keys, label, group, when, remap?}`), imported by `web/src/keymap.ts` and read by the server (`server/src/keymap.rs`, `include_str!`; `help.rs` renders the `?` dialog's Calendar column from its `Calendar` rows). Palette hints take `keyOf(id)` from the table.

- Pref `keymap` (in `app_kv['prefs']`, returned by `GET /prefs.json`, set by `POST /settings`): an object `{id: key}`; `{}` resets. Only rows with `remap: true` (single-key actions: done, waiting, move, label, reply, ...). A `POST` with `keymap` replaces the whole object.
- Validation (`keymap::validate`, 400 with the message in `p.error`, nothing saved): known remappable id; the value is one printable, non-space character; not a chord prefix (`g`, `f`, `*`); not used by another action (stricter than per scope: any list / reader / Screener key counts, incl. `Shift X` capitals and `1`-`6`); no two ids on one key. A key an action gives up counts as free (swaps work). Entries equal to the default are dropped.
- Browser: `settings.ts` mirrors it to `localStorage` `pref:keymap`; `islands/keys.ts` translates the pressed key (`keymap-core.ts::translateKey`): a target acts as the original, a freed original does nothing; not inside `g` / `*` chords. Calendar / composer / `f` chord keys are not remapped. Settings page: section "Keyboard" (Save keys, Reset keys).

fix2 keys: ids also cover calendar single keys (`calendar:d` … `calendar:r`), the composer letter of Ctrl/⌘ Shift D / L / I (`compose:Ctrl/⌘ Shift D` …, stored lower-case, letters and digits) and the second key of `f` chords (`filter-unread` … `search-gmail`, lower-case). Each of these is its own namespace: `POST /settings` checks uniqueness and prefixes only against keys of the same namespace (calendar: also not `g` / `f` / `*`), so `d` may be Done in lists and Day view in the calendar.

## Drafts, keys, paging (fix3)

- Drafts scan: after the first sync (`Syncer::scan_drafts`, after `initial()`) the worker searches
  All Mail for `DRAFT` once and imports the newest 100 through `draft_import::import`; marker
  `app_kv['drafts_scan_v1']`. Connection / timeout errors end the session (retry on reconnect);
  other errors and failed imports are logged, counted in `drafts_scan_tries`, and the marker is set
  after 3 tries; a draft skipped on purpose counts as done.
- Imported files: a Gmail-written draft's attachments become held uploads
  (`outbox_attachments.draft_key`, ids in `fields.atts`) up to `draft_mime::limit_for(cfg, from)`
  = min(provider cap, 25 MB); a file over the remaining cap is skipped (logged). A re-save of the
  same Gmail draft replaces the files of its earlier import. An import with skipped files or a
  stubbed body (> 25 MB) is partial (`app_kv['draft_partial:<message-id>']`): exporting an edit
  never trashes its Gmail original.
- Keys: a Gmail draft whose slot (`<thrid>` or `new`) holds another non-empty or unmirrored draft
  goes to `<slot>:<gm_msgid>` (e.g. `new:1790…`, `77:1790…`); a slot is never overwritten by a
  different Gmail draft. `GET /drafts` = JSON `[{key, subject, to, updated_at, origin}]`
  (`origin` `local` | `gmail`), newest first, only `new` / `new:*`, empty drafts skipped.
  `GET /compose?draft=new:<digits>` binds the new-mail form to that key (hidden `input[name=draft]`).
  Palette "Drafts…" lists them (`drafts-list-core.ts`).
- SSE `event: draft-changed`, data `{"type":"draft_changed","key":"…","kind":"imported"|"dropped"}`:
  `imported` on every import (scan and live), `dropped` when `gmail_drafts::vanished` drops an
  unchanged local draft. An open composer on that key (`islands/drafts-remote.ts`, lazy) shows
  "Updated from Gmail" (applied when it has no unsaved edits, else `Use Gmail's` / `Keep mine`)
  or "Sent or deleted in Gmail" (`Discard` / `Keep`, Keep = `PUT` again).
- Key remap, more namespaces: `reader` fold keys (`fold-next` Shift J, `fold-prev` Shift K,
  `fold-all` Shift E, `fold-open` o / Enter), `categories` (`cat-next`, `cat-prev`, `cat-pick`,
  `cat-accept`, `cat-clear`, `cat-search`; digits and Enter fixed), `cal-dialog` (`cal-dialog:1`
  … `:3` scope, `:s` / `:d` guests; the dialog's `kbd` follows), `list:Shift G` remappable
  (uppercase target shows "Shift X"). Main keys are checked per namespace (a key freed in the
  reader does not free it in the list). `more.ts` / `fold.ts` do not translate the second key of a
  `g` / `*` chord (`keymap-core.ts::chordTracker`). The shell's `?` Calendar column shows the
  remapped keys for a request with a full session (others get defaults); shell responses send
  `Cache-Control: private, no-cache` and `Vary: Cookie`.
- Paging: a container tail with `asof` drops a thread that has a message with id > `asof` and
  whose `last_message_at` sorts before the tail cursor (it is on page 1 after the next refresh);
  a re-ingested old thread (new id, old date) stays in its tail. Needs-action, label and zen lists
  render flat (no stacks), their tails carry no `asof`; keyset tails there neither skip nor repeat
  (a thread with new mail leaves the window).

## Star sync and Sent retry (fix WP-4)

- Per-message star: migration 029 adds `messages.flagged` (Gmail's `\Flagged`, set at ingest and
  by flag fetches) and `messages.star_at` (unix ms when our own `\Flagged` STORE was accepted,
  written by `imap_queue::done`). A thread is pinned while any of its messages is flagged; it is
  recomputed only when a fetch changes a message's star, so an unstar seen in a batch that covers
  only part of the thread unpins once nothing is starred, and a read of an unstarred message
  never drops a pin. Existing pinned threads count all their messages as starred.
- Stale echo: `refresh` notes the time before its `CHANGEDSINCE` fetch
  (`apply_flag_changes_since`); a message whose star STORE was accepted at or after that time, or
  that has a live queued `\Flagged` row, keeps its stored star.
- "Not filed" Retry (`POST /outbox/{id}/refile`) and the worker's APPEND pass share
  `worker::retry_unarchived`, which takes a single-flight claim per outbox row
  (`append_claim`) and rechecks that the row is still due: a row is APPENDed once even when both
  run at the same moment.
- MoveOut / APPEND write-ahead (`db/imap_jobs.rs`, table `imap_jobs` in migration 029): the
  caller (`trash::move_out`, `worker::append_sent`) stores the job (one row per key:
  `move:<thrid>`, `append:<outbox id>`; raw MIME in `raw`), then sends the request on the
  channel as before (its ack still answers). The worker drops the row once Gmail answered (OK or
  NO); a connection error keeps it, and `run_jobs` runs leftover rows on (re)connect (restart,
  offline time). Both jobs are idempotent (move skips messages already gone; APPEND searches for
  the copy). A released trash claim and a trash undo drop the thread's move row. New kinds (e.g.
  a Gmail Drafts APPEND): a `Job` variant + key + a case in `sync::job_command`.

## Send separately

`POST /send` with `separate=1` and two or more distinct To addresses (case-insensitive) queues
one mail per address: To = that address only, so nobody sees the others. Fewer than two
addresses, or `separate` absent / `0`, is an ordinary send.

- New mail only: `thread`, `resend` or `mode=reply|all|forward` answer 400 "send separately is
  only for new mail"; a non-empty Cc or Bcc answers 400 "send separately cannot use Cc or Bcc".
- One transaction: N `outbox` rows with the same From, subject, body (signature included),
  `send_at` (send later works) and files. Each row has its own Message-ID and no
  In-Reply-To / References. The first row holds the uploads; the others get copies
  (`outbox_attachments::copy_files`, `fwd = 1`).
- The rows share `outbox.batch_id` (migration 035). The toast's `data-outbox-id` is the batch
  id: `DELETE /outbox/{batch}` cancels all rows or none (`outbox::cancel_batch`; copies are
  dropped, the uploads become pending once). `DELETE /outbox/{row id}` (scheduled list) cancels
  that one copy. `after` does nothing (no thread).
- `/outbox/scheduled` and "Send failed" list one row per copy, each with its one recipient;
  each copy retries, fails and is filed in Sent on its own.
- Threading: each copy is its own Sent message (APPEND or provider copy), so Gmail gives it its
  own `X-GM-THRID`; a reply from recipient k carries In-Reply-To = copy k's Message-ID and lands
  in copy k's thread (ingest keys threads on `gm_thrid`).
- Manual check (Gmail side, not testable here): Gmail may group sent copies with the same
- Cost: the copies of a file share its bytes (`outbox_attachments.blob_of`, migration 037), so `/send` writes no file data again (4 recipients x 4 files of 4 MB: 116 -> 35 ms in the in-memory test; the file DB saves 3x the WAL I/O). Deleting a holder row (sent, discarded) hands the bytes to one copy first. `/send` has no stages: it answers once, after one transaction; the browser can show "Sending..." until the response. Uploads (`POST /uploads`) must have finished before Send (the form holds the ids).
  subject into one conversation in its own UI. Send separately to two of your own addresses and
  check Sent shows separate conversations and each reply joins its own.

## Projects

A project `Acme` is the Gmail user label `Projects/Acme` (plan: `docs/plans/projects-plan.md`; code
`db/projects.rs`, `web/project_routes.rs`, `web/project_templates.rs`). Names: trimmed, 1-60 characters,
no `/`, no leading `\`, not `.` / `..`, unique ignoring case against every label. A Gmail label
`Projects/A/B` shows as project `A/B`, read-only (`editable: false`; rename / delete answer 409). The
parent `Projects` is never shown. Project labels are not in `GET /labels`, the label picker
(`GET /threads/{id}/labels` `available`), the sidebar Labels list or `ThreadInfo.labels`; they are in
`ThreadInfo.projects`. `label:Projects/Acme` search still matches; `project:acme` (lower case, `-` for
spaces) is the project operator. Mutations answer `HX-Trigger: mail-changed`, push SSE `thread_updated`
(up to 200 threads per rename / delete) and wake the IMAP worker; a failed queue insert is a 503 with
nothing changed. JSON with `Accept: application/json`; errors as in "Conventions".

| Method | Path | Input | Output |
|---|---|---|---|
| GET | `/projects` | `?p=<name>` | page `section#projects` (first project, or `p`; 404 unknown `p`); no projects: `.empty` + `button[data-proj-act=new]` |
| GET | `/projects.json` | | `[ProjectSummary]` sorted by name |
| GET | `/view/project` | `?p=`, `f`, `after` / `n` / `offset` / `limit` | rows like `/view/label` (keyset tail `li.more`), unstacked; 404 unknown |
| GET | `/projects/contacts` | `?p=` | `li.proj-person` items / `[ProjectContact]` |
| POST | `/projects` | `name` | 201 `ProjectSummary`; 409 exists; 400 invalid |
| POST | `/projects/rename` | `from`, `to` | `ProjectSummary`; 409 target exists or read-only; 404; 400 |
| POST | `/projects/delete` | `name`, `confirm` (= `name`, else 400) | `{"deleted","threads"}` |
| GET / POST | `/threads/{id}/projects` | POST: `project`, `op=add\|remove`, `create=1` | `{"gm_thrid","projects":[..],"available":[..]}`; 404 unknown thread / project |
| POST | `/projects/bulk` | `project`, `op`, `create`; `ids` (repeated) or `group` (stack key, `container`) or `view` + `bulk=all` (+ `f`) | `{"threads","changed":[ids],"project"}` |
| POST | `/send` | + `project`, `create_project=1` | as today; unknown project: 400, nothing stored |

`ProjectSummary`: `{"name","label","threads","unread_threads","last_at","contacts","hue","editable"}`
(threads exclude trash / spam). `ProjectContact`: `{"addr","name","sent","recv","last_at","mine"}`
(`recv` = mails from them, `sent` = mails I sent them, in the project's threads).

Markup of `GET /projects` (attributes as in the plan): `section#projects.projects[data-view=projects][data-project]`
with `aside.proj-side` (`header.proj-side-head` h2 + `button[data-proj-act=new]`, `ul.proj-list[role=listbox]`
of `li.proj[role=option][data-project][data-threads][data-unread][data-editable][aria-selected][style=--h]`
holding `a[href="#projects?p=.."][hx-get="/projects?p=.."][hx-target="#list"]` and `span.n`) and `div.proj-main`
(`header.proj-head`: `h1[data-proj-name]`, `button[data-proj-act=rename]`, `button.btn-danger[data-proj-act=delete]`
(both `disabled` + `title` when not editable), `nav.proj-tabs` with `button[data-proj-tab=mail|people|files][aria-pressed]`
and counts; `div.proj-mail[hx-get="/view/project?p=.."][hx-trigger=load]`; `ul.proj-people[hidden]` of
`li.proj-person[data-addr][data-mine]` with `.avatar`, `b`, `.addr`, `span.n[title="received / sent"]`).

Activity axis (in the same `GET /projects` answer, between `header.proj-head` and `div.proj-mail`; no extra
request): `section.proj-tl` when the project has any live mail, else absent. Source:
`db/project_timeline.rs::read`, the newest 1000 messages of the project's live threads, oldest first, `sent` =
from one of my identities. Attributes (`project_timeline::encode`): `data-now` (server unix time),
`data-t0` (first message, unix s), `data-thr` (distinct thread ids, space separated, first-seen order),
`data-pts` (space separated tokens `<seconds since t0, base 36><+ sent | - received><thread index, base 36>`,
about 10 bytes per message). Static markup: `div.tl-top` (`h2.proj-tl-head` "Activity", `span.tl-sum` "n sent ·
n received", empty `nav.tl-zoom`) and an empty `div.tl-axis[role=group]`. The projects chunk
(`project-axis.ts`, pure `project-axis-core.ts`) draws one line (first mail left, today right, `span.tl-now`,
end labels `.tl-edge`, ticks `.tl-tick` in years / months / weeks / days / 6 h) and `button.tl-dot[data-n]`
circles: radius 4-14 px by count, filled share = sent (`--s`), ring = received; neighbours closer than 3 px
merge (pixel distance, redone on resize), so circles never overlap. Hover / focus shows `div.tl-tip[role=tooltip]`
(counts, date range). Click: a circle spanning >= 60 s zooms to its first..last mail (`section[data-depth]`,
`nav.tl-zoom`: crumbs "All › range", `button.tl-out` "Zoom out", Esc; Left / Right move between circles); a
single mail (`data-thrid`) opens its thread in `#pane`. Hidden on the People tab (`#projects[data-tab=people]`).

Build stamp (all routes): the shell carries `meta[name=app-build]` and every non-static answer `X-App-Build`
(`web::build_id`: 4 bytes of each of the embedded `app.css` / `app.js` SHA-256, hex; absent without a web
build). `build-check.ts` (chunk `late.ts`, after the first rows) compares them on htmx answers and shows a
"A new version of the app is ready · Reload" toast, reloading by itself while the tab is hidden and no
`form#compose` is open.

Rows: in `/view/project` every `li` has `data-kind` and the row's `.meta` starts with
`span.chip.chip-kind[data-kind]`: the container id (`screener`, `needs-answer`, `waiting`, `feed`,
`paper-trail`, `done`) or `todo` (label `To do`), `snoozed`, `sent` (all messages mine); text Screener, Needs
answer, Waiting, Feed, Records, Done, To do, Snoozed, Sent. Priority snoozed, todo, sent, container. No kind
chip in other views. Rows and the thread header show `.chip-project[data-project]` per project (header: an
`a[href="#projects?p=.."]`); rows carry `data-projects` (JSON), the thread article too. The thread toolbar's
`.tb-extra` has `button[data-act=project]` ("Project (Shift P)"). The compose form has
`div.row.cf-project` with `select#compose-project[name=project][data-island=project-field][data-create]`
(options `""` + projects) and hidden `input[name=create_project]`; a reply preselects the thread's project
when it has exactly one. The sidebar has `a.projects-link[href="#projects"]` (count = number of projects).

Gmail: create = local label + `imap_jobs` `CREATE` (exists = OK); add / remove = thread-wide
`imap_queue` STORE row (`uids: []`, resolved when it runs); rename = rewrites labels, queued rows and
pending compose rows, one `RENAME` job (merge fallback when the target exists in Gmail); delete = local
labels dropped, one `DELETE` job (mail stays). Label jobs run before queued STOREs; while one is pending,
Gmail's LIST / flag echo does not undo the local view.

Compose: `POST /send` with `project` stores `project_pending(message_id, outbox_id, label)` per outbox row
(send separately: one per row) in the send's transaction; ingest of the sent copy (matched by Message-ID)
labels its thread, so `gmail_smtp` and APPEND providers behave alike and undo / cancel need no rollback
(cancel / discard drop the row; rows older than 30 days are pruned). `create_project=1` creates an unknown
`project` in the same transaction.

### Project files

`GET /view/project/files?p=<name>&offset=<n>`: every attachment of the project's live threads, newest message
first (a message's files in download order), 100 per page; 404 unknown project. `li.proj-file` holds
`a.proj-file-name[href="/messages/{gm_msgid}/attachments/{idx}"][download]`, `span.proj-file-meta` (type and
size), `span.proj-file-from[title=<address>]` ("You" for my own), `span.proj-file-date > time` and
`a.proj-file-open[hx-get="/threads/{id}"][hx-target="#pane"]`. More pages: `li.proj-files-more > button`
(replaces its `li`). No files: `li.proj-files-empty`. On the page: tab `button[data-proj-tab=files]` ("Files N")
and `ul.proj-files[hidden]`, loaded by the htmx event `proj-files` when the tab is shown while empty.

### Timeline export (.md)

`GET /projects/export.md?p=<name>`: download (`text/markdown`, `attachment`,
`<slug>-timeline-<YYYY-MM-DD>.md`, `no-store`). `# <name>`, then `Timeline export · <date UTC> · N messages`,
then one line per live message (threads in Trash excluded) of the project's label, oldest first
(max 20,000):
`- 2026-12-11 14:03 UTC · Name <addr> · Subject · [thread](<base_url>/threads/<gm_thrid>)`.
Times are UTC (the server has no time zone); `\ [ ] < > \` * _` in names and subjects are escaped.
404 for an unknown project. Button `a.proj-export` in the project head. Code:
`export/timeline.rs`, `db/project_timeline.rs::export_rows`, `web/project_routes.rs::export_md`.

### Todo in kaihuman

No API: `POST /threads/{id}/kaihuman` (webhook promote, 409 when disabled) is gone. The browser opens
`{app_url}/quick-todo#text=..&url=..` (`docs/kaihuman-integration.md`, "Todo link").

## Rule ops and rule_runs API (home-rules WP-A)

Condition `op` (stored in `conditions_json`; old rules parse unchanged, default `contains`):
`contains`, `equals`, `regex` (advanced), `starts_with`, `ends_with`, `not_contains`, `is_empty`,
`not_empty`. All case-insensitive. `value` is required except for `is_empty` / `not_empty` (any
value is ignored; a missing header / list-id / stack counts as empty). `negate` still inverts.
"From domain is x" is the editor's shortcut for `{field:from, op:ends_with, value:"@x"}`.

### rule_runs API

Table `rule_runs` (migration 038): one row per rule hit, kept 14 days (pruned hourly by the
timers tick, `db::rule_runs::prune_if_due`). Columns: `at` (unix s), `rule_id`, `rule_name`
(copied; empty if the rule was gone at insert), `source` (`ingest` | `apply`), `gm_thrid`,
`gm_msgid` (NULL for `apply`), `from_addr`, `subject`, `actions` (JSON array of rule actions).
Written by `imap/sync.rs::ingest` (every rule that matched a new live message, not backfill, not own
mail) and `smart_rules::apply_to_existing` (not dry runs).

Rust (`db/rule_runs.rs`): `insert(conn, at, rule_id, source, gm_thrid, gm_msgid, from, subject,
&actions)`, `list(conn, Range{since,until}, rule_id?, limit, offset)` newest first,
`counts_by_rule(conn, range)`, `count(conn, range)`, `prune(conn, now)`. `until` is exclusive.

`GET /rules/runs?days=1..14&rule=<id>&limit=<=500&offset=` (default `days=1`, `limit=50`): pane
page "Rule log" (linked from Rules and the rule editor) or, with `Accept: application/json`,
`{days, rule, total, offset, limit, by_rule:[{rule_id, rule_name, n}], runs:[...]}`. `days` is a
rolling window, not a calendar day.

## Home (home-rules WP-B)

`GET /home?tzo=<Date.getTimezoneOffset()>` (htmx into `#list`; sidebar "Home" first under Views, `g b`, `#home`, palette, pref `start=home`). HTML only, all sections server-rendered (`web/home.rs`, queries `db/home.rs`):

- **Mail per day**: SVG heat map, 53 weeks (Monday rows first), received mail per local day (mail not from my identities, read from `messages` via `idx_messages_received`). Levels 0..4 = none, then the quarter of days with mail each count falls in by mid-rank (ties share a level); cells carry `data-tip`.
- **Report**: Yesterday (each number vs the 7-day daily average as `N× usual` from 2×, `+N` / `−N vs avg`, `≈ usual` within max(2, 10%), nothing when the average is under 2) / Last 7 days (the 7 full local days before today), switched by radios (`name=home-rep`, CSS `:has`). Received, sent, rules run (`rule_runs`), Done / deleted / spam (`action_hours`), unique senders, busiest local hour, Needs answer open now, top 5 senders (link = `from:` search), "+N emails from M others" + "Show all" (up to 50).
- **Arrivals**: bars 24 h (per UTC hour, labelled in local time; default) / 7 d / 4 w (per local day) from `arrival_hours`; radios `name=home-ar`; a "Table" disclosure lists the values.
- **Rules at work**: `rule_runs` of the last 7 days grouped by rule (busiest first), each a `details` with its newest 25 runs (link to the thread, `applied` = from "apply to existing mail"); buttons "Full log" (`/rules/runs`, WP-A) and "Edit rules".

Storage: migration 039 `arrival_hours(hour, n)` (insert trigger on `messages` for mail not in `app_kv` `stats_me`, last 28 days; seeded once; the trigger prunes rows older than 28 days; deleting mail does not lower it) + index `idx_messages_received(received_at, from_addr)`. Migration 040 `action_hours(hour, kind, n)`, kinds `archived` / `deleted` / `spam`, kept by triggers on `threads` (container to `done`, `trashed_at` set; `trash_dest = 'junk'` = spam); an undo (leaving Done, trash cleared within 15 min) takes one back from the current hour; pruned at 28 days on insert. Hours, not days: the server has no time zone, local days are cut from hours.

Browser: `home.ts` chunk (loaded with `late.ts`): tooltips for `.home [data-tip]`, remembered radios (localStorage `home:home-ar`, `home:home-rep`), heat map scrolled to the newest week on narrow screens. `today-core.ts::isTodayPath` adds `tzo` to `/home` as for `/today`.


## Agent API

Off unless `[agent] enabled = true` (then the server refuses to start without the proxy secret). Everything is under the proxy check: only a fresh `X-Proxy-Sig` signed by the Pages Function passes (the raw `X-Proxy-Auth` secret is refused here), and the client IP comes only from that signature. No cookie works here and no bearer works on the web routes.

- Endpoint: `POST /mcp` (JSON-RPC 2.0 over HTTP, one request per call, no batches; `initialize`, `tools/list`, `tools/call`). `Authorization: Bearer <token>` only. A token in the query = 400, any `Origin` header = 403, GET = 405. Bodies <= 256 KB, 4 calls at once, 20 s timeout.
- OAuth (for connectors): `/.well-known/oauth-protected-resource[/mcp]`, `/.well-known/oauth-authorization-server`, `GET /oauth/authorize` (PKCE S256, `resource` = `<base_url>/mcp`), `GET /oauth/resume`, `POST /oauth/consent` (session + fresh passkey step-up), `POST /oauth/token` (code, refresh; rotation with reuse detection). A client only connects within 10 minutes of "Connect" on `/security/agents`.
- Tokens: access 10 min, refresh rotated, grants 1-30 days; personal tokens (`kmp_...`) hold read scopes + `drafts.write` only, live 1-7 days, and work only from their network: `anthropic` or an allow list `cidr:<a>,<b>` (1-16 entries, IPv4 /16 or narrower, IPv6 /32 or narrower; never `any`). Every grant records the addresses it was used from (`agent_grant_ips`, shown on `/security/agents`); a personal token used from a new address writes audit event `new_ip` and a notification. Only SHA-256 hashes are stored.
- Scopes: `mail.search`, `mail.read`, `contacts.read`, `calendar.read`, `drafts.write`, `send.request`, `organize.write`. `tools/list` shows only the tools a grant may call.
- Tools (writes need an `idem` key of 8-64 chars): `whoami`; `search_mail {query, cursor?}`, `list_mail {view, cursor?}` (needs-answer, waiting, feed, records, todo, needs-you, screener), `list_labels`, `list_projects`, `get_thread {thread}` (newest 8 messages), `find_contacts {query}` (>= 2 chars), `list_events {from, to, cursor?}`; `list_drafts`, `get_draft {draft}`, `save_draft {draft?, to[], cc[], subject, body, thread?}`, `delete_draft {draft}`, `request_send {draft}` (flags the draft; the owner sends); `set_labels`, `move_thread`, `set_todo`, `mark_read`, `set_project` (<= 20 threads each, mirrored to Gmail).
- Results: mail text is cleaned (hidden text, control / bidi characters, URLs reduced to `[link: host]`), capped, and wrapped in `[[mail:<nonce>]]` markers (untrusted data). Security mail (codes, resets) and Screener mail come as metadata + `withheld`. Reads never mark read; trash / spam are out of reach.
- Limits per grant (calls / window): any 60/min, search 30/min, bodies 100/h (500/day), drafts 20/h, organize 120/h, send requests 10/h (30/day, 10 waiting); 20 refused calls in 10 min suspend the grant.
- Errors: HTTP 401 (token missing, bad, expired, revoked), 403 (network not allowed, suspended), 429, 503 (paused); tool errors are `isError` results with `{error, note}` (`insufficient_scope`, `invalid_draft`, `idem_conflict`, ...).
- Owner side: `/security/agents` (clients, Connect, grants, personal token, Pause / Revoke all, audit log); agent drafts are `agent:<grant>:<n>` keys in the draft list, open in the composer with a banner, and Send needs each first-contact recipient ticked.
- CLI: `email-agent` (`crates/email-cli`), see `docs/deploy.md`, "Agent access".
- `save_draft` with `thread` refuses a security thread (`withheld_thread`) or a Screener thread (`screener_thread`); an agent draft's send quotes nothing unless the owner's form names a quote.

### Known limits (Agent API)

From `docs/plans/agent-api-r2.md` section 5 and the final review (`docs/plans/agent-api-review.md`):

1. Bearer tokens have no sender constraint: a stolen access token works for 10 minutes inside its scopes and network class.
2. Cloudflare and Anthropic see tokens in clear (same trust as the session cookie; Anthropic holds the refresh token by design).
3. An injected agent can lie in chat and leak what it read through another tool of the same client; the server limits volume (500 bodies a day) and withholds the worst classes.
4. Owner approval fatigue on held sends: mitigated by first-contact ticks, limits and no bulk approve.
5. Security and hidden-text detection are heuristics: colour-on-colour text and new phrasing pass (injection corpus in `server/tests/agent_corpus`).
6. From addresses are unverified until a DMARC verdict is stored at ingest.
7. Compromised known senders and subscribed newsletters still deliver injections.
8. The OAuth server is our own code (small surface, tests per RFC 9700 item).
9. Organize actions can hide mail for a while (reversible and logged).
10. The password-login gate guards the consent page.
11. Rate buckets live in memory (a restart resets them); list cursors are offsets; search scans at most 600 hits per page; text past the cap ends in `[truncated]`.
12. `/oauth/token` shares 4 slots with the metadata routes and reads the body inside a slot: slow senders can delay refreshes (availability only).
13. Anyone who knows a client id can spend the 10-minute pairing window with one `GET /oauth/authorize` (the owner presses Connect again; no access gained).

## Size labels (migration 042)

Archived threads carry one Gmail label by total size (sum of RFC822.SIZE of their
messages, MiB): `Size/10MB+` (> 10), else `Size/5MB+` (> 5), else `Size/1MB+` (> 1), else
none. Only container Done, not trashed / reported spam (a trashed thread keeps what it had).

- Storage: `messages.size` (NULL = unknown), `threads.size_bytes` (triggers on `messages`
  insert / delete / size or thread change), `threads.size_label` = label last mirrored
  (`'?'` after a new message: the whole thread is relabeled so the new message has it too).
- Size at ingest: `FetchedMessage.size` (`uid_fetch_capped` asks RFC822.SIZE), else the raw
  length (never a stub's).
- Backfill: `Syncer::size_pass` (each worker pass, in `run_commands` before `run_queue`):
  `UID FETCH <set> (UID RFC822.SIZE)` for rows with NULL size, 500 UIDs x 5 per pass, IDLE
  1 s while more remain; marker `app_kv` `size_backfill` `{"after":<messages.id>,"done":bool}`
  (resumable; UIDs Gmail no longer has stay NULL). A refused FETCH skips its batch.
- Labels: `db::size_labels::reconcile` (after the backfill is done; 500 threads per pass)
  reads the partial index `idx_threads_size_due` (wanted != mirrored), edits the stored
  labels and queues one `imap_queue` Labels row per thread (whole thread, add the wanted
  label, remove the other two); equal rows share a STORE. Any container change (routes,
  rules, timers, ingest) is picked up on the next pass: no per-route code.
- Filter: the labels show under Labels in the sidebar at once (`thread_labels`) and
  search `label:"Size/10MB+"` works.

## Mobile API (`/api/v1`, WP-S1 read side)

Shapes: `server/src/web/api/model.rs` (plan `docs/plans/mobile-plan.md`, section 3). Errors are
`{"error":{"code","message"}}`. Read routes: `GET /home?tzo=`, `/list/{view}?after&asof&n&stack`
(containers by keyset, `todos` / `set-aside` / `snoozed` by position: `next` = rows already sent),
`/screener`, `/threads/{id}` (does not mark read), `/messages/{gm_msgid}/html?images=0|1`,
`/messages/{gm_msgid}/attachments/{n}`, `/search?q=&snap=&n=` (also `after=<snap>.<pos>`; `next` is
`<snap>.<pos>`; a gone snapshot answers 409 `stale`), `/identities`. Aliases of the web handlers:
`/drafts*`, `/uploads*`, `/contacts/suggest`, `/prefs.json`, `/zero/tick` (form body), `/events`.
`/meta` has `demo: true` only for the mock router.

Row details (mobile5-rows): every `Thread` (lists, stacks' `newest`, search, thread doc) may carry
`dev` (`templates::devmail` on sender + subject + snippet: `{source: github|npm|crates, repo?, kind:
pr|issue|ci|release|security|package|account|other, status: open|merged|closed|failed|passed|info,
ref?, title, needs?, status_label?}`), `category` (sender category id), `warn` (link check, desktop
"Double-check") and `invite` (`{kind: invite|update|cancelled|reply, when?, answer?: yes|maybe|no}`);
each is omitted when absent. The app draws them with `mobile/src/ui/dev-core.ts` (sender
"GitHub · owner/repo", ref before the title, chip line).

`GET /widget?tzo=` (iOS widgets, plan `docs/plans/mobile4-widgets.md`): `{v:1, at, open, needs_you,
needs_answer:{total,unread}, screener:{senders}, waiting:{total}, todos:{total},
zero:{streak,best,done_today}, agenda (<= 3 events of today / tomorrow not ended yet),
top (<= 3 "Needs you" threads {id,from,subject,at,unread}, a stack once)}`. The app builds the same
shape from `/home` (`mobile/src/widgets/snapshot-core.ts::fromHome`); the widget extension fetches it
with the device Bearer token when its stored copy is older than 10 min.

### Actions and send (WP-S1 write side)

`POST /api/v1/actions` `{ops: Op[]}` (at most 50, else 400 `too_many_ops`; at most 500 ids per op) ->
`{results: [{ok, error?, undo?: Op[]}], counts, open, needs_you}`. Ops run in order on the web's own
cores (`routes::apply_container`, `move_routes::move_thread_core`, `stack_routes::group_move_core` /
`group_trash_core`, `routes::screener_decide_core`, `state_routes::snooze_core` / `unsnooze_core`,
`thread_state::set_todo` / `set_pinned`, `trash`); each thread is one transaction that also stores
its Gmail rows in `imap_queue`. A failing op (unknown id, bad container, 409 for `untrash` after the
undo window) answers `ok: false` + `error` and does not stop the next; ids of that op before the
failure stay applied and no `undo` is returned. `done` on a to-do completes it (label `To do` removed, the thread stays in Done, like desktop); its `undo` is `{op:"todo", on:true, prev}` (the mobile Mail list's To do card uses this). `undo` is the inverse op list (`done` / `move` / `screen` /
`stack_done` -> `move` back per previous container with `always: false`; `trash` / `stack_trash` ->
`untrash`; `read` / `unread` -> the other, only when `\Seen` changed; `snooze` / `unsnooze` -> `snooze`
with the old time or `unsnooze`; `todo` / `aside` -> same op with the old `on`). `move` saves a stack /
sender rule for sorting targets unless `always: false`; the undo does not remove that rule (gap).
`screen` takes every Screener thread of `addr` (no domain scope).

`POST /api/v1/send` (`SendIn`) -> `SendOut {outbox_id, undo_until, moved_to?}`: the web's `POST /send`
(`compose::send_core`; `SendForm::from_api`: `reply_all` = web `all`, `tzo` = minus the web's `tz`,
`uploads` = `atts`). A reply moves its thread by the `after_send` pref (default `done`); `moved_to` is
that container when the thread moved. No send-later, forward, project or separate send over the API.
`DELETE /api/v1/outbox/{id}` -> 204 (also a batch id; restores the after-send move) or 409 `too_late`.

### Mobile API: curl list (mock demo, no token)

```bash
B=http://127.0.0.1:8099/api/v1
curl -s $B/meta                                   # {api, name, build, demo:true}
curl -s "$B/home?tzo=0"
curl -s "$B/widget?tzo=0"
curl -s "$B/list/needs-answer?n=20"               # next -> &after=<next>&asof=<asof>
curl -s $B/screener
curl -s $B/threads/<id>
curl -s "$B/messages/<id>/html?images=0"
curl -s "$B/search?q=invoice"
curl -s $B/identities
curl -s $B/drafts ; curl -s $B/prefs.json ; curl -s "$B/contacts/suggest?q=a"
curl -s -X POST $B/actions -H 'content-type: application/json' \
  -d '{"ops":[{"op":"done","ids":["<id>"]}]}'
curl -s -X POST $B/zero/tick -d "day=$(date -u +%F)"
curl -s -X POST "$B/uploads?name=a.txt" -H 'content-type: text/plain' -d hi
curl -N $B/events                                 # SSE
```

`DEMO_MOBILE_DIST=<dir>` makes the demo (mock mode) also serve an Expo web export at `/m/`.

### Mobile API v2: triage (WP-S3)

Shapes: `docs/plans/mobile2-plan.md`, section 3 (`api` stays 1, all additive). Code: `server/src/web/api/actions/ops2.rs`,
`api/{list,thread,send,device,search}.rs`, `api/triage/{config,rsvp,agenda}.rs`.

- New ops on `POST /actions`: `mute`, `needs` (`on`), `remind` (`at`, 0 clears, past = `bad_time`), `label` / `project`
  (`add`, `remove`), `delete_after` (`days` 0..3650, 0 cancels, `restore` = undo date), `spam`, `not_spam`, `stack_move`
  (`key`, `from`, `to`, `always?`; `to == from` = `same_container`). Every result carries `undo` (post it back unchanged).
  `label` refuses app labels, `Projects*`, `Delete/*`, `Size/*` and system labels (`bad_label`); a nested project is `conflict`.
  `spam` reports the thread (hidden, moved to Gmail Spam by the sweeper after the undo window; a thread in Trash = `deleted`);
  `not_spam` accepts a stored thread id or a Gmail spam-snapshot id (message or thread); snapshot-only mail gets no undo.
- `GET /list/{spam|trash|needs-you|label?l=|project?p=}`: flat `ListPage`, keyset `after=<at>.<id>`. Spam items use `gm_thrid`.
- `GET /list/sent`: flat `ListPage` of live threads holding a message from one of my addresses (same test as search `in:sent` / `from:me`), newest sent first. Items: `at` = time of my newest message in the thread (the cursor `after=<at>.<id>` pages on it), `to: [Who]` = its recipients (To, then Cc; my own addresses left out unless nobody else is on it). `to` is omitted in every other view.
- `GET /threads/{id}`: `unsub`, `invite?` (`can_answer` only for the newest message), `thread.state.remind_at?`,
  `thread.state.delete_on?`, `thread.projects?` (also on list / search / home items).
- `POST /threads/{id}/rsvp` `{"answer":"yes|maybe|no"}` -> `{"answer","via":"calendar|mail","moved":{from,to}|null}`.
- `GET /agenda?tzo=&days=1..31` -> `{"connected","items":[{id,start,end,all_day,title,where?,answer?}]}` (cancelled / declined left out).
- `POST /send` adds `mode:"forward"` (needs `thread`, re-attaches files, never moves), `send_at` (scheduled; `SendOut.send_at`),
  `after` (`stay|done|waiting`, wins over the pref; outbox cancel undoes it), `project` (existing only), `resend_of` (409 when taken).
- `PUT /device` `scope: important|all` writes the app-wide `notify_scope`. `GET /search?gmail=1`: one page of the stored threads
  Gmail names (`notice` counts the rest), 503 `gmail_unavailable` on failure.
- `GET /config`: `kaihuman_url?`, `calendar`, `notify_scope`, `categories`, `delete_after_days` `[14,30,182,365]`, user `labels` with hue.

```bash
ID=$(curl -s $B/list/feed | jq -r '.items[0].id // .items[0].newest.id')
curl -s -X POST $B/actions -H 'content-type: application/json' \
  -d '{"ops":[{"op":"label","ids":["'$ID'"],"add":["Receipts"],"remove":[]}]}' | jq '.results[0].undo'
curl -s "$B/list/label?l=Receipts" ; curl -s $B/list/spam ; curl -s $B/list/trash
curl -s $B/list/needs-you ; curl -s $B/list/sent ; curl -s "$B/list/project?p=Acme"
curl -s $B/threads/390 | jq '.invite,.unsub'
curl -s -X POST $B/threads/390/rsvp -H 'content-type: application/json' -d '{"answer":"yes"}'
curl -s $B/config ; curl -s "$B/agenda?tzo=-60&days=14"
```

### Mobile API v2: manage (WP-S4, WP-Q2)

Shapes: `docs/plans/mobile2-plan.md`, section 3; Rust shapes `server/src/web/api/manage/model.rs`. Code:
`server/src/web/api/manage/{activity,projects,rules,senders,outbox,prefs,signatures,sync,unsubscribe}.rs`.

- `GET /activity?tzo=&range=24h|7d|4w`: heat map, report, arrivals, rules at work (Home view data).
- `GET|POST /projects` (`{"name"}`), `POST /projects/rename` (`{"from","to"}`, case-insensitive conflict = 409),
  `GET /projects/contacts?p=`.
- `GET /rules` -> `{"smart":[Rule],"sender_total"}`; `POST /rules`, `PUT|DELETE /rules/{id}`, `POST /rules/{id}/state`
  (`{"enabled"?, "position"?}`, `position` is 1-based), `POST /rules/preview` (`{"conditions"}` -> `{n,threads}`),
  `GET /rules/from-thread/{id}`, `POST /rules/{id}/apply`.
- `GET /sender-rules?q=&after=` -> `{"items","next"}` (`next` is `null` on the last page).
- `GET|PUT /senders/category` (`?addr=` -> `{"category"|null,"source"}`; PUT `{"addr","category"|null,"domain"?}`).
- `GET /outbox` -> `{"scheduled","failed","unfiled"}` (ids are opaque strings); `POST /outbox/{id}/send-now|discard|refile`,
  `GET /outbox/{id}/resend` (prefill; send it with `resend_of`). A cancel of an RSVP mail (web `DELETE /outbox/{id}`, tested; the API route shares `compose::cancel_core`) moves
  the thread back like the Undo of the move (`after_send:<id>`, `compose::record_after_send`).
- `PUT /prefs` (partial prefs object), `GET /signatures`, `PUT /signatures/{addr}`.
- `GET /sync/problems` -> `{"items":[{id,thread?,subject?,kind,add,remove,tries,error?,at}]}`; `POST /sync/problems/{id}/retry`,
  `DELETE /sync/problems/{id}`. `POST /threads/{id}/unsubscribe`.
- Bare threads (stack `newest`, search `items`, thread doc `thread`) carry `"t":"thread"` like list items.
  `GET /config` also sends `dev_label?` (hidden from the label picker with the app labels).

```bash
curl -s "$B/activity?tzo=-60&range=7d" | jq '.report.week'
curl -s $B/projects ; curl -s "$B/projects/contacts?p=Acme%20relaunch"
curl -s -X POST $B/projects -H 'content-type: application/json' -d '{"name":"Garden"}'
curl -s $B/rules | jq '.smart[0]'
RID=$(curl -s $B/rules | jq -r '.smart[0].id')
curl -s -X POST $B/rules/$RID/state -H 'content-type: application/json' -d '{"enabled":false}'
curl -s -X POST $B/rules/$RID/state -H 'content-type: application/json' -d '{"position":2}'
curl -s "$B/sender-rules?q=example" ; curl -s "$B/senders/category?addr=alerts@builds.example.org"
curl -s $B/outbox | jq '.failed'
OID=$(curl -s $B/outbox | jq -r '.failed[0].id') ; curl -s $B/outbox/$OID/resend
curl -s -X PUT $B/prefs -H 'content-type: application/json' -d '{"after_send":"stay"}'
curl -s $B/signatures ; curl -s $B/sync/problems
PID=$(curl -s $B/sync/problems | jq -r '.items[0].id') ; curl -s -X POST $B/sync/problems/$PID/retry
```

## Delete rules and Delete in…

Gmail labels are the truth; no table or column. Smart-rule actions (`POST /smart-rules`):
`{"type":"delete"}` trashes the thread (same path as the Delete key: hidden at once, committed to
Gmail Trash by the sweeper after the undo window, logged in `delete_log`; it wins over every
other effect) and `{"type":"delete_after","days":30}` (1..=3650, else 400) archives the thread
(Done) and adds `To be deleted` + `Delete/YYYY-MM-DD` (UTC date now + days); an older `Delete/*`
label of the thread is removed. Both apply on live mail and in `POST /smart-rules/{id}/apply`.

Routes (form body, JSON answer, Gmail ops queued like other routes, 503 when the queue insert fails):

- `POST /threads/{id}/delete-after` `days=N` -> `{"prev":"<container before>","date":"YYYY-MM-DD","label":"Delete/YYYY-MM-DD"}`.
  `cancel=1` [`restore=<container>`] removes `To be deleted` and every `Delete/*`, and moves back
  when `restore` is given -> `{"prev":..}`. 400 for bad days / container, 404 unknown thread.
- `POST /threads/delete-after` `ids=1,2,3` + `days=N` or `cancel=1` [`restore`] ->
  `{"threads":n,"changed":[..],"prev":{"<id>":"<container>"},"date":"YYYY-MM-DD"}`.

Daily job (`workflow::timers::delete_due`, at start and once per UTC day): every live thread with
a `Delete/<date>` label whose date is today or earlier, carried by every message of the thread, is trashed (a thread with a message without that label, such as a later reply, is kept and only loses its schedule labels) and scheduled for commit, and its `To be deleted` / `Delete/*` labels are removed in the same transaction (Gmail ops queued), so a restore in Gmail is not trashed again; labels
that do not parse as a valid `YYYY-MM-DD` are ignored. `To be deleted` and `Delete/*` are hidden
from the sidebar Labels and from row label chips; a row shows `span.chip.chip-delete` ("Deletes 14 Mar",
title "Deletes on <date>") and `data-delete-on` on `div.thread-row` and `article.thread`.

## Inbox zero: Sweep and suggestions

Plan: `docs/plans/zero-plan.md`. Migration 043 (`triage_log` + column `human`, `suggestion_verdict`,
`threads.notice_kind`). Code: `server/src/zero/{sweep,suggest}`, `workflow/notice.rs`,
`db/{triage_log,notice,expire}.rs`, `push/sweep_nudge.rs`, routes `web/api/zero.rs`. Thread ids
are decimal strings, like every `/api/v1` id.

- **Notice kinds** (`workflow::notice::kind`, automated / bulk senders only): `code`, `security`,
  `ci`, `shipping`, `order`, `receipt` (that precedence). Stored at ingest as `threads.notice_kind`
  (latest message), backfilled at start (`app_kv notice_v1`). Smart rules: field `kind`, action
  `{"type":"keep_newest"}` (older live threads of the same stack key go to Done; `ci` only when the
  new message is ok, and only older ci threads).
- **Learning**: every Done / Delete / Move / To do done by me writes one `triage_log` row (`via` =
  key | bulk | sweep | rule | expire | api; undo drops it). Suggestions use the last 60 days, never
  rows via rule / expire. Bars: deleted >= 3 and >= 80 % unopened -> delete (alt delete_after 7);
  deleted >= 3 after reading -> delete_after (median preset 1 / 7 / 14 / 30); Done >= 5 and >= 80 %
  unopened -> archive; Done >= 5 read from Needs answer, never answered -> move to Records. People
  only get "move"; answered senders and keys with a rule get nothing; Finance / Health / Gov /
  Personal need double counts. Dismiss: 30 days, the second for good.
- **Sweep** sources in order: `expired:<kind>` (code > 1 day, shipping / order > 30 days; Delete),
  `superseded:<key>` (older threads of a stack with a newer ci ok / delivered; Done), `proposed`
  (v16 proposals; Delete), `notice:<key>` (automated mail in Needs answer by stack else sender;
  Move to Feed when never answered, else Done), `feed:<key>` (Feed / Records stacks and senders
  with 2+ threads; Done, or `unsub_delete` with List-Unsubscribe and 0 opened in 30 days),
  `todo:stale` (To do older than 14 days; Keep), `rest` (Feed / Records unread > 3 days; Done).
  One thread, one batch. `keep` hides a batch for the UTC day until a new thread joins it.
- **Expiry** (F4): prefs `feed_expire_days` / `records_expire_days` (strings, "0" = off): unread,
  not flagged / pinned / snoozed / To do / in a project -> Done, daily (`timers::expire_due`),
  logged via expire.
- **Nudge** (F7): prefs `sweep_at` ("HH:MM" | "off") and `tzo` (minutes, `getTimezoneOffset()`):
  once per local day, when Sweep has >= 3 batches: Web Push note with `url` `#sweep`, APNs alert
  with `url` `kmail://sweep`.
- **Screener** (F5): `GET /api/v1/screener` senders carry `suggest` (`paper-trail` for receipt /
  order / shipping / security, `done` for code, `feed` for bulk mail).

Rust functions over `&AppState` (desktop cookie routes call these): `zero::sweep::{batches, act,
undo, setup}`, `zero::suggest::{list, accept, dismiss, after}`.

```bash
B=http://127.0.0.1:8099/api/v1   # mock demo: DEMO_MOCK=1 cargo run -p email-server --example demo
curl -s $B/sweep | jq '.total, .est_seconds, [.batches[] | .id]'
curl -s $B/suggestions | jq '.items[] | {key, text}'
# Act on a batch (ids ∩ batch only); `undo` is posted back as it came.
curl -s -X POST $B/actions -H 'content-type: application/json' \
  -d '{"ops":[{"op":"sweep","batch":"notice:from:noreply@mediamarkt.de","ids":["9908","9909"],"action":"move","to":"feed","rule":true}]}'
curl -s -X POST $B/actions -H 'content-type: application/json' \
  -d '{"ops":[{"op":"sweep_undo","undo":{"ops":[...],"rule_id":1}}]}'
curl -s -X POST $B/suggestions/accept -H 'content-type: application/json' \
  -d '{"key":"from:noreply@stripe.com","action":"delete","apply":false}'      # {"rule_id","applied"}
curl -s -X POST $B/suggestions/dismiss -H 'content-type: application/json' -d '{"key":"list:<digest.dev.example>"}'
curl -s -X POST $B/sweep/setup -H 'content-type: application/json' \
  -d '{"notice_rules":["code","shipping","order","ci","security","receipt"],"feed_expire_days":7,"records_expire_days":30}'
curl -s -X PUT $B/prefs -H 'content-type: application/json' -d '{"sweep_at":"08:00","tzo":-60}'
```

`/api/v1/actions` ops done / trash / move answer an optional `suggest` (`{key,text,evidence,actions}`)
when the action crossed a bar (at most 3 a day); op `sweep` answers `done` (ids) and `rule_id`.
Deviations from the plan's JSON: string ids; `alts` never holds `keep` (it is the To do default);
`keep` answers `done: []`; the sweep move does not save a "move sticks" rule (only "+ rule" does).

## Inbox zero, round 2

- Machine mail never waits in Needs answer: a new thread that triage (a sender rule, often an
  old Screener `y`) put in Needs answer goes to its notice kind's container
  (`triage::machine::redirect`, via `triage::dest::suggest_dest`; Records by default, Feed for
  bulk, Done for `review`) when the sender is automated. Login codes and deadlines within a day
  stay. "Automated" now also matches no-reply words inside a longer local part
  (`googleplay-noreply@`, `noreply+billing@`, `do_not_reply@`).
- Notice kinds `account` (subscription, plan, trial, Abo, Kündigung, Vertrag; Records) and
  `review` (rate your …, How did we do, Umfrage, Bewerte; Done, life 7 days). Both are on the
  Sweep setup card and in the mobile setup list.
- Deadlines (`workflow/deadline.rs`): a trigger word (`by`, `until`, `ends`, `expires`, `due`,
  `bis`, `fällig`, `endet`, …) followed by a date (`Jan 8, 2027`, `31. Dezember`, `08.01.2027`,
  `2027-01-08`) in the subject or the first 600 body characters. Automated, non-bulk mail that
  lands in Records or Feed gets a follow-up reminder at 07:00 UTC the day before
  (`thread_state::set_reminder`); it comes back to Needs answer, flagged, unless someone wrote.
- Feed and Records leave the Gmail inbox (`Container::in_gmail_inbox`: only Screener, Needs
  answer, Waiting keep `\Inbox`); moving back into one of those adds it again. Existing Feed /
  Records mail is archived once by `db::inbox_out::pass` (whole-thread `imap_queue` rows,
  marker `app_kv` `inbox_out_v1`). Labels `c/feed` / `c/paper-trail` stay.
