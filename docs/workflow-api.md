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

### Smart rules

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
 {"type": "mark_read"}, {"type": "set_needs_action", "value": true}, {"type": "move_to_dev"}]
```

`move` takes a container name: `screener`, `needs-answer`, `waiting`, `feed`, `paper-trail`,
`done`. `archive` is `move` to `done`.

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
labels), `ListLabels`, `FetchSpam`, `Spam` (`not-spam` / `delete`).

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
