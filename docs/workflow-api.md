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

`ApplyResult`: `{"dry_run", "matched", "changed", "sample": [ThreadInfo, … up to 20]}`.

`BulkResult`: `{"threads", "changed": [gm_thrid, …]}`.

## Endpoints

### Stacks

| Method | Path | Input | Output |
|---|---|---|---|
| GET | `/groups` | `?container=` (default: every container except `done`) | `[GroupSummary]`, newest activity first |
| GET | `/groups/threads` | `?key=&container=` | `[ThreadInfo]` of the stack |
| POST | `/groups/action` | `key`, `action` = `archive` \| `read` \| `label` \| `unlabel`, `label` (for label actions), `container` (scope, optional) | `BulkResult` |
| POST | `/groups/recompute` | none | `{"changed": n}`; regroup stored mail (after config edits) |

Kinds and keys:

- `github`: `github:<owner>/<repo>` from `List-ID: owner/repo <repo.owner.github.com>`; for
  older rows without headers, from a `@github.com` sender and a `[owner/repo]` subject.
- `npm`: `npm:<package>` (or `npm`) for `@npmjs.com` senders; the package comes from a
  `name@1.2.3` in the subject.
- `crates`: `crates:<crate>` (or `crates`) for `@crates.io` senders.
- `bulk`: `domain:<domain>` for other mail with `List-Id`, `List-Unsubscribe` or
  `Precedence: bulk|list|junk` (older rows: threads in `feed`).
- Configured kinds from `[[groups]]` in `config.toml` (see `config.example.toml`).
- Personal mail and my own messages get no stack.

Stacks are set at ingest and recomputed for all threads at every start.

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
| POST | `/threads/{id}/container` | `container`, `always` = `1` (optional) | note "Moved to Feed · always for a@b.c" (JSON: `{"gm_thrid", "container", "previous", "rule": {"pattern", "created", "previous"} \| null}`); `409` when the sender is blocked |
| POST | `/rules` | `pattern`, `container` (sorting containers) | note; saves an allow rule (undo of a replaced one); `409` on a blocked pattern |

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
Screener), `/view/needs-action`, `/view/label?label=`, `/search?q=`. Parsing and SQL live in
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
| POST | `/smart-rules` | `name`, `enabled` (default true), `conditions` (JSON), `actions` (JSON) | `SmartRule`, `201` |
| GET | `/smart-rules/{id}` | none | `SmartRule` |
| POST or PUT | `/smart-rules/{id}` | same as create | `SmartRule` |
| DELETE | `/smart-rules/{id}` | none | remaining `[SmartRule]` |
| POST | `/smart-rules/{id}/enabled` | `value` = `true` \| `false` | `SmartRule` |
| POST | `/smart-rules/{id}/position` | `position` (1-based) | reordered `[SmartRule]` |
| POST | `/smart-rules/dry-run` | `conditions` (and optional `actions`), unsaved | `ApplyResult` (count only) |
| POST | `/smart-rules/{id}/apply` | `dry_run` = `true` to only count | `ApplyResult`; applies to stored mail and mirrors to Gmail |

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
 {"type": "mark_read"}, {"type": "set_needs_action", "value": true}]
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

## Storage (migration 004)

- `messages.headers_json`: top-level headers (lowercase names, unfolded, capped 512 chars
  each and 8 KiB total; transport headers such as `Received` and `DKIM-Signature` dropped).
- `threads.group_kind`, `group_key`, `group_title`, `needs_action`.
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
