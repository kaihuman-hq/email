# Projects: plan

Decisions only. Coded against the contract below by two parallel work packages (WP-S server,
WP-W browser). API text goes into `docs/workflow-api.md`, "Projects" (WP-S writes it).

## 1. Label scheme

- Project `Acme` = Gmail user label `Projects/Acme` (nested; Gmail shows it under `Projects`).
  Constant `PROJECT_PREFIX = "Projects/"` in `server/src/db/projects.rs`; no config key.
- Name rules (`projects::valid_name`, pure): trimmed, 1-60 chars, no `/`, no leading `\`, not `.`/`..`,
  case-insensitive unique. Flat only (no sub-projects). A Gmail label `Projects/A/B` (made in Gmail)
  is shown as project `A/B`, read-only for rename / delete (button disabled, reason in `title`).
- The parent `Projects` label is never shown anywhere and never deleted.
- Truth = X-GM-LABELS. Local mirror = existing `gmail_labels` + `thread_labels` (+ `messages.labels_json`).
  Thread-wide like other labels: adding puts the label on every stored message of the thread
  (`ImapCommand::SetLabels { gm_thrid, uids: [] }` through `routes::queue_imap` -> `imap_queue`).
  A thread is in a project when any of its messages has the label (union, as today), so later
  mail in the thread stays in the project without a new STORE.
- Hidden from Labels: `imap/labels.rs::is_project(label)` (`== "Projects"` or starts with `Projects/`);
  `wf::list_labels`, the label picker `available`, the sidebar Labels list, `/labels` JSON and the
  label filter of smart rules skip them. `label:Projects/Acme` search still works; new operator
  `project:acme` (case-insensitive, `-` for spaces) in `db/search_query.rs`.
- Thread rows / thread header show a project chip `.chip-project` (not a label chip).

## 2. Gmail operations

| Action | Local (one transaction) | Gmail |
|---|---|---|
| create | insert `gmail_labels` | `imap_jobs` row `Job::CreateLabel{label}` -> `CREATE` (exists = OK) |
| add / remove thread | `thread_labels` + `labels_json`, then `imap_queue` row | `UID STORE +/-X-GM-LABELS` (existing path) |
| rename A -> B | rewrite `gmail_labels`, `thread_labels`, `labels_json`, queued `imap_queue` rows (add/remove arrays), `project_pending` | `Job::RenameLabel{from,to}` -> `RENAME "Projects/A" "Projects/B"` (Gmail renames the label on every message) |
| delete | drop from `gmail_labels`, `thread_labels`, `labels_json`; drop queued rows naming it; drop `project_pending` | `Job::DeleteLabel{label}` -> `DELETE "Projects/A"` (Gmail removes the label from all mail; messages stay) |

- New `Job` variants in `db/imap_jobs.rs`; keys `label:<lower name>` (a later job for the same
  label replaces the earlier one only when same kind; rename chain A->B->C stored as two rows, run in id order).
- `run_jobs` runs label jobs before `run_queue` in a pass, so no STORE uses a name Gmail does not know yet.
- Echo guard: while a `label:` job is pending, `replace_gmail_labels` (LIST at connect) keeps the
  local view (does not re-add the old name / drop the new one), and `apply_flag_changes` ignores
  the old name for those threads. Helper `imap_jobs::pending_label_names(conn) -> (gone, added)`.
- RENAME refused with NO because target exists in Gmail: job fails -> merge fallback: STORE new label on
  the threads, then `DELETE` old (job `Job::MergeLabel{from,to}`). Other NO: backoff like other jobs,
  visible on `/sync/problems` (kind `label`).
- Encoding: `labels::encode` (modified UTF-7) for every mailbox name.

## 3. Assign at compose

- Compose form field `select[name=project]` (one project; empty = none). Server renders it with
  all projects; reply forms preselect the thread's project when it has exactly one.
- `POST /send` takes `project` (unknown name = 400, nothing stored; `create_project=1` creates it in
  the same transaction). Stored per outbox row in `project_pending` keyed by the row's
  Message-ID header (send separately = one row per To).
- Apply = at ingest: `imap/sync.rs::ingest` (live and backfill) looks up the new message's
  `message_id_header` in `project_pending`; on hit, in the message's savepoint: add the label
  thread-wide locally + `imap_queue` row, delete the pending row. Covers `gmail_smtp` (Gmail files
  the copy itself), APPEND providers (`AppendSent` / refile) and replies alike. No label at send time,
  so undo / cancel / scheduled need no rollback of labels.
- Reply with a known thread: also add the label to the thread at once at provider success
  (`sender/worker.rs` after `mark_sent`, via `projects::apply_on_sent(conn, outbox_id)`), so the thread
  shows in the project before Sent is ingested. Pending row stays until ingest labels the sent copy.
- Cleanup: `outbox::cancel`, `cancel_batch`, `discard_failed` delete the row's pending entry;
  rows older than 30 days are pruned at start (sent but never filed).
- Drafts keep `project` as a field (server `drafts` JSON is the form; WP-W adds it to the saved fields).
  Gmail Drafts copies carry no project.

## 4. DB (migration 036 `036_projects.sql`)

```sql
CREATE TABLE project_pending (
  message_id TEXT PRIMARY KEY,   -- Message-ID header of the outgoing mail, with <>
  outbox_id  TEXT NOT NULL,
  label      TEXT NOT NULL,      -- full label, "Projects/Acme"
  created_at INTEGER NOT NULL
);
CREATE INDEX idx_project_pending_outbox ON project_pending(outbox_id);
CREATE TABLE project_meta (      -- local only, optional per project
  label      TEXT PRIMARY KEY,
  hue        INTEGER,            -- chip / sidebar dot; NULL = derived from name hash
  created_at INTEGER NOT NULL
);
```

No project table of truth: the project list = `gmail_labels` rows with the prefix, plus labels
seen in `thread_labels` (as `list_labels` does today). Counts from `thread_labels`
(`idx_thread_labels_cover`), trash / spam excluded. Contacts from `messages` of the project's
threads: `from_addr` + `stats_rcpt` view (To / Cc), own identities flagged `mine`, grouped by address.

## 5. Routes, JSON, markup contract

All need the session cookie; mutations answer `HX-Trigger: mail-changed` + SSE `thread_updated`;
JSON with `Accept: application/json`; errors as in "Conventions".

| Method | Path | Input | Output |
|---|---|---|---|
| GET | `/projects` | `?p=<name>` optional | page fragment (below), first project or `p` selected |
| GET | `/projects.json` | none | `[ProjectSummary]` sorted by name |
| GET | `/view/project` | `?p=`, `after`, `n`, `offset`, `limit`, `f` (like `/view/label`) | rows, keyset tail `li.more` |
| GET | `/projects/contacts` | `?p=` | contacts fragment / `[ProjectContact]` |
| POST | `/projects` | `name` | 201 `ProjectSummary`; 409 exists; 400 invalid |
| POST | `/projects/rename` | `from`, `to` | `ProjectSummary`; 409 target exists; 404 unknown |
| POST | `/projects/delete` | `name`, `confirm` (must equal `name`) | `{"deleted", "threads"}` |
| GET | `/threads/{id}/projects` | none | `{"gm_thrid", "projects":[..], "available":[..]}` |
| POST | `/threads/{id}/projects` | `project`, `op` = `add` \| `remove`, `create=1` | same as GET |
| POST | `/projects/bulk` | `project`, `op`, `ids` (repeat) or `group` (stack key) or `view` + `bulk=all` (as `/view/{view}/bulk`), `create=1` | `BulkResult` + `{"project"}` |
| POST | `/send` | + `project`, `create_project` | as today |

`ProjectSummary`: `{"name":"Acme","label":"Projects/Acme","threads":12,"unread_threads":2,
"last_at":1765300000,"contacts":7,"hue":210,"editable":true}`.
`ProjectContact`: `{"addr","name","sent":n,"recv":n,"last_at","mine":false}` (sent = mails I sent to them in the project).
`ThreadInfo` gains `"projects":["Acme"]`; `labels` no longer lists project labels.

Page markup (`web/project_templates.rs`):

```html
<section id="projects" class="projects" data-view="projects" data-project="Acme">
  <aside class="proj-side">
    <header class="proj-side-head"><h2>Projects</h2>
      <button type="button" data-proj-act="new">New project</button></header>
    <ul class="proj-list" role="listbox">
      <li role="option" class="proj" data-project="Acme" data-threads="12" data-unread="2"
          data-editable="true" aria-selected="true" style="--h:210">
        <a href="#projects?p=Acme" hx-get="/projects?p=Acme" hx-target="#pane">Acme</a>
        <span class="n">12</span></li>
    </ul>
  </aside>
  <div class="proj-main">
    <header class="proj-head"><h1 data-proj-name>Acme</h1>
      <button data-proj-act="rename">Rename</button>
      <button data-proj-act="delete" class="btn-danger">Delete</button>
      <nav class="proj-tabs"><button data-proj-tab="mail" aria-pressed="true">Mail 12</button>
        <button data-proj-tab="people">People 7</button></nav></header>
    <div class="proj-mail" hx-get="/view/project?p=Acme" hx-trigger="load">…rows…</div>
    <ul class="proj-people" hidden>
      <li class="proj-person" data-addr="ann@x.example" data-mine="false">
        <span class="avatar">…</span><b>Ann</b> <span class="addr">ann@x.example</span>
        <span class="n" title="received / sent">5 / 3</span></li></ul>
  </div>
</section>
```

- Rows in `/view/project` = ordinary `templates::thread_list` rows (unstacked, keyset like label view),
  plus kind marking: `li[data-container]` (existing) and new `data-kind` = container id, or `todo`,
  `snoozed`, `sent` (all messages mine, `RowMeta.mine`), `trash` never listed. Chip
  `span.chip-kind[data-kind]` with text (Screener, Needs answer, Waiting, Feed, Records, Done, To do,
  Snoozed, Sent) first in `.meta`. Row actions as everywhere (six buttons; More -> palette).
- Empty project: `empty::view("project", ..)` with "Add conversations with Shift P".
- No projects: `empty::basic` + New project button.
- Sidebar: entry "Projects" (icon `folder`, `href=#projects`, count = number of projects) under Labels
  header's sibling; hash `#projects` / `#projects?p=Name`; `g j`.
- Thread toolbar (`templates::thread_view`): `.tb-extra` button `data-act="project"` (icon `folder`,
  title "Project (Shift P)"); header chips `.chip-project[data-project]` per project, click opens it.
- Compose (`templates::compose`): row `div.cf-project` with
  `select#compose-project[name=project][data-island=project-field]` options `""` + projects,
  `data-create` allowed; `input[name=create_project][type=hidden]`.
- Confirm dialogs use existing `.btn-primary.btn-danger` dialog; delete text:
  "Delete project Acme? The Gmail label Projects/Acme is removed from 12 conversations. Mail stays."

## 6. Keys, palette, bulk (WP-W)

- `Shift P` (list + reader, remap): project picker for cursor row / picked rows / open thread / stack
  head (stack -> `/projects/bulk group=`). Picker = `label-core.ts` ordering (exact, prefix, substring,
  "Create project …"); shows checked state for the thread's projects; Enter toggles.
- `g j`: go to Projects. Keymap rows: `project` ("Add to project", group Handle mail), `any:g j`.
- In the Projects view: `j/k` rows, `[` / `]` previous / next project, `Shift R` rename;
  delete only by button (confirm dialog, focus on Cancel; no key).
- Palette: "Add to project…", "Remove from project…", "Go to project…" (mode `goto-project`),
  "New project", "Projects". Composer: "Set project…".
- Bulk bar: icon-only `.minor` button `data-bulk="project"` (folder) -> same picker, `/projects/bulk`.
- Row hover: no seventh button (More opens the palette with the project entries first).

## 7. Edge cases

- Same thread in several projects: allowed; chips for each; rows show in each project.
- Thread trashed / spam: hidden from project lists and counts; label stays in Gmail.
- Rename / delete while offline: local first, jobs retry; `/sync/problems` lists failed `label` jobs.
- Project made / renamed / deleted in Gmail: next LIST + flag refresh picks it up (no pending job).
- Name differing only in case from an existing label: 409. Non-ASCII names: UTF-7 round trip tested.
- Delete with 10k threads: local delete is one statement per table; no per-thread STOREs (Gmail DELETE).
- Pending row whose sent copy is never ingested (not filed): pruned after 30 days; Retry filing applies it.
- Send separately / scheduled / undo / failed: per outbox row; cancel / discard remove the row.
- Gmail limit: label name length ~225; we cap at 60.
- A smart rule `add_label "Projects/…"` works (label path); the editor lists projects in its own group.
- Search `label:` for a project still matches; sidebar Labels list never shows them.

## 8. Tests

WP-S (`server/tests/projects.rs` + unit): name rules; `is_project` filtering in `list_labels` /
`/labels` / picker; create -> job row; add / remove thread -> `imap_queue` row thread-wide; bulk ids,
stack, view; rename rewrites local tables + queued rows; rename collision 409; delete removes local
labels + job; jobs run after restart (fake IMAP `tests/imap_queue/fake.rs`: CREATE, RENAME, DELETE,
NO on RENAME -> merge); LIST echo during pending job keeps the local view; `/send project=` stores
pending per outbox row (separate send: n rows); ingest of the sent Message-ID labels the thread
(gmail_smtp path and APPEND path); cancel / discard remove pending; reply labels the thread at
provider success; `/view/project` keyset paging + `data-kind` for each kind; contacts (from, To, Cc,
mine flag, trash excluded); `project:` search operator; UTF-7 names; JSON shapes.
WP-W: `project-core.test.ts` (picker order, toggle state, hash parse `#projects?p=`), keymap test
covers `Shift P` / `g j`; e2e `web/e2e/projects.mjs` (fresh mock demo): `g j` opens view, project
click lists mixed kinds with chips, People tab, `Shift P` on a row adds + chip appears, bulk add of
3 rows, compose new mail with project -> outbox row has it, rename, delete with confirm, Labels
sidebar has no `Projects/` entries, phone width layout (list above, rows below).

## 9. Work packages (parallel, file ownership)

Contract = sections 1-6. Neither WP edits the other's files; shared docs: WP-S owns
`docs/workflow-api.md`, WP-W owns nothing in `docs/` except screenshots `docs/design/projects/`.
`docs/agents/project.md` note added at merge by the parent.

### WP-S (server)

Owns: `server/migrations/036_projects.sql`; `server/src/db/projects.rs` (new), `db/mod.rs` (migrate
036), `db/imap_jobs.rs` (Job variants), `db/workflow.rs` (filters, `ThreadInfo.projects`),
`db/outbox.rs` (cancel hooks), `db/search_query.rs` + `db/search.rs` (`project:`);
`server/src/imap/{labels.rs,client.rs,sync.rs}` (is_project, RENAME / DELETE / CREATE, run_jobs,
ingest hook, echo guard); `server/src/sender/worker.rs` (apply_on_sent);
`server/src/web/project_routes.rs` + `project_templates.rs` (new), `web/mod.rs` (routes),
`web/compose.rs` (`project` field), `web/templates.rs` (sidebar entry, toolbar button, chips,
`data-kind`, compose row), `web/empty.rs`, `web/routes.rs` (shell/sidebar), `web/mock.rs` if needed;
`server/examples/demo/projects.rs` (new: 3 projects, mail across all containers incl. sent, one
renamed-in-Gmail case, one `A/B` nested) + its hook in `examples/demo`; tests `server/tests/projects.rs`;
`docs/workflow-api.md` "Projects".
Done = CI steps of `AGENTS.md` green; demo serves the markup of section 5.

### WP-W (browser)

Owns: `web/src/projects.ts`, `project-core.ts` (+ test), `projects.css` (new);
`web/src/islands/project-field.ts` (compose select + create), `islands/actions.ts` (`Shift P`
handler, `g j` in `GOTO`), `islands/keys.ts`, `islands/bulk.ts` (bulk button + picker),
`islands/palette.tsx` (entries, `goto-project` mode), `islands/drafts.ts` / `draft-core.ts`
(`project` field), `keymap.json`, `keymap.ts`, `filters.ts` (`NAMED` hash `projects`), `main.ts`
(view init), `list-cache.ts` / `view-prefetch-core.ts` only if Projects is cached (default: not),
`web/index.html` (help rows if static), `web/e2e/projects.mjs`, screenshots `docs/design/projects/`.
Codes against section 5 markup with a hand-written fixture until WP-S lands; the e2e runs at merge.
Done = `node --test web/src/*.test.ts`, `pnpm build`, e2e on the merged mock demo.

Merge order: WP-S, then WP-W. Next free migration after this: 037.

## Deviations (WP-S)

Read by WP-W at merge.

1. Projects view target: the in-page project links and the sidebar entry load into `#list`, not
   `#pane` (`hx-target="#list"`, as WP-W assumes). Thread toolbar button `data-act="project"` as specified.
2. `imap_jobs` keys are `label:<kind>:<lower full label>` (`label:create:projects/acme`,
   `label:rename:…` keyed by `from`, `label:delete:…`, `label:merge:…`). The key is the table's
   primary key, so a per-kind key is what lets a same-kind job replace the earlier one while a
   different kind is kept. `imap_jobs::list` skips label rows; they run from `list_label_rows`
   in `sync::run_label_jobs` (before `run_queue`).
3. Rename or delete of a project whose `CreateLabel` job has not run yet rewrites the create job
   (create under the new name) or drops it (no DELETE), instead of queuing RENAME / DELETE.
4. A RENAME answered NONEXISTENT counts as done. A DELETE answered NO also counts as done (label already gone).
   Other refusals keep the row, log a warning and end the label pass. They retry on the next pass with no
   backoff columns and are **not** listed on `/sync/problems` yet (`imap_jobs` has no
   `tries` / `last_error`; adding them needs a migration).
5. Echo guard: besides LIST (`replace_gmail_labels`), `projects::guard_labels` rewrites labels from
   FETCH answers (flag refresh and ingest): a pending rename reads as the new name, a pending delete is dropped.
6. Errors: an unknown project on `POST /threads/{id}/projects` and `/projects/bulk` gives 404 (on `/send` 400, as specified).
   Rename or delete of a read-only (nested) project gives 409. Only nested names (`A/B`) are
   read-only; a flat label made in Gmail is editable.
7. `/projects/bulk` `group=` takes an optional `container` (stack key scope, as `/groups/move`).
8. Tests are split: `server/tests/projects.rs` (HTTP), `server/tests/projects_sync.rs` (fake IMAP),
   unit tests in `db/projects/tests.rs`, `db/search_query.rs`, `sender/worker.rs`.
9. Markup additions: compose row is `div.row.cf-project`, `ul.proj-people` has an `aria-label`, `ul.proj-list` has
   `aria-label="Projects"`. The resend form (`resend_routes.rs`) has no project row (merge: added, see below).
10. Gaps: no APPEND-provider-specific ingest test (same ingest path as the Gmail copy); in the project view a
    To do thread shows its `To do` label chip next to its kind chip; the smart-rule editor does not list projects as a
    group (it reads `/labels`, which hides them); `node scripts/deny.mjs` fails on new `lettre` 0.11.24
    advisories (RUSTSEC-2026-0665..; fix: `lettre` >= 0.11.26), not caused by this WP (lockfile untouched;
    merge: `lettre` =0.11.26).

## Merge (WP-S + WP-W)

- Contract checked: toolbar `data-act="project"`, Projects view in `#list`, keymap `when: "list"`,
  `GET /threads/{id}/projects` JSON `{gm_thrid, projects, available}`: all as WP-W assumed; only the e2e fixture
  had `hx-target="#pane"` (now `#list`).
- "Edit and resend" renders the compose "Project" row, preselecting the failed row's pending project
  (`projects::pending_for_outbox`; a deleted project = "No project"); test `resend_form_preselects_the_failed_rows_project`.
- Boot fetch knows `#projects` (`boot-core.ts`, `theme-init.js`).
- `web/e2e/projects.mjs` (full, fresh mock demo): 25 / 25; the thread-header check opened the thread with
  `htmx.ajax` and then navigated away (`page.goto('/threads/id')` loads the shell), now waits for the article.
