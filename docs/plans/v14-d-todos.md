# To do (UX v14-d): plan

Goal: park a thread as a personal to-do, out of the regular lists, listed in its own view.

## Decisions

- Name: **To do** (Gmail label `To do`, view title "To do", hash `#todos`, route `GET /view/todos`).
  Distinct from Waiting (others owe me), Set aside (pinned, stays visible everywhere), Snooze (time).
- Truth = the Gmail user label `To do` in `thread_labels`, so a label set in Gmail shows up in the
  view with no extra sync code. Migration 016 adds `threads.todo_prev TEXT` (container to return to).
- Mark (`t`, palette "Add to To do", Move palette target "To do", thread toolbar More, bulk bar):
  remember container in `todo_prev` (`done` -> `needs-answer`), move to `done`, add label `To do`
  (mirrored with `ImapCommand::SetLabels` through `wf::apply_effects`). Rows leave the list.
- Pseudo container `todo`: `POST /threads/{id}/container container=todo` marks it (so `m` palette,
  undo and bulk moves work unchanged). Rows rendered in the To do view carry `data-container="todo"`,
  so the row actions all apply there:
  - Done (`e`) = complete: label removed, stays in Done.
  - Waiting / Move = leave To do into that container (label removed).
  - `t` in the view = put back: label removed, back to `todo_prev` (if still in Done).
  Any explicit container move (`apply_container`) of a To do thread clears the label + `todo_prev`.
- `POST /threads/{id}/todo value=true|false` (JSON or chips), `GET /view/todos` newest first.
- New mail from someone else on a To do thread: it stays To do. If triage moved it out of Done it
  goes back to Done; it stays unread (bold, on top of the view, counted in the sidebar badge).
  `needs_action` is left as triage set it. Own mail: nothing.
- Sidebar: "To do" under Needs you, count = unread todos (accent) else total. `g t`, palette
  "Go to To do", `#todos`. Empty state via `state_list`.
- Row hover actions stay the fixed six (no new button).
- Mock: demo threads with the `To do` label (one unread with a fresh reply).

## Gaps (accepted)

- A label set in Gmail lists the thread in To do but does not move it out of its container.
- Undo of "complete" re-adds To do with `todo_prev` = Needs answer (original lost).
- Whole-folder bulk (`/view/{view}/bulk`) is not offered in To do (no container), like other views.
