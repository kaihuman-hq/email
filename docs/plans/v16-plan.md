# v16 plan: inbox-zero game (WP-A), delete proposals (WP-B)

Reads `v16-r2.md` (design, thresholds). Two independent packages. Shared files, one line or one block each: `server/src/db/mod.rs` (`MIGRATIONS`), `server/src/web/mod.rs` (`.merge`), `web/src/islands/palette.tsx`, `web/src/islands/keys.ts`, `server/examples/demo/main` (seed call), `docs/workflow-api.md`, `docs/agents/project.md`. Test first in both.

## WP-A: inbox-zero game

- Migration `018_zero_days.sql`: `zero_days(day TEXT PRIMARY KEY, visits INTEGER NOT NULL DEFAULT 0, peak INTEGER NOT NULL DEFAULT 0, zero_at INTEGER, zero_hits INTEGER NOT NULL DEFAULT 0)`.
- New files: `server/src/db/zero.rs` (`record(conn, day, open, now) -> Day`, `streak(conn, today) -> Streak{current, best, zero_today}`, `grid(conn, today, weeks)`), `server/src/web/zero_routes.rs`, `web/src/zero.ts`, `web/src/zero-core.ts` (+ `.test.ts`), `web/src/zero.css`, `server/tests/zero_game.rs`, `server/examples/demo/zero.rs`.
- Edited: `web/empty.rs` (streak chip in `facts`, class `zero-now`), `web/src/zen.ts` (streak line in `.zen-done`), `web/src/main.ts` (init).
- API: `POST /zero/tick` form `day=YYYY-MM-DD` (browser local day; refused when more than 1 day from server UTC) -> JSON `{open, zero, first_today, streak, best, peak}`; `GET /zero` page (streak, best, 12-week grid, on/off switch); `POST /zero/pref` `on=0|1` (`app_kv` `zero_game`).
- Rules: zero = `empty::load` definition; streak skips days without a row, a row without `zero_at` ends it; `peak` = max open count of the day.
- UI: chip "Inbox zero · day 6" in empty-state facts; once per day (`first_today`) ring pulse + "From 14 to zero"; zen "Nothing left" gets the same line; `/zero` grid cells none / visited / zero. Off = nothing rendered, no recording.
- Browser: `zero.ts` posts on load and on `mail-changed` (debounce 2 s); `zero-core.ts`: `localDay(date)`, `celebrate(resp, lastShownDay)`.
- Keys: `g y` opens `/zero`; palette "Inbox zero streak", "Toggle inbox-zero game".
- Tests: `db/zero.rs` unit (streak with gap days, broken by a non-zero visit, best, peak), `tests/zero_game.rs` (tick with open mail, then zero, `first_today` once, bad day refused, pref off), `zero-core.test.ts`.
- Mock: `demo/zero.rs` seeds 30 days (two gaps, one miss, current streak 6).
- Docs: `workflow-api.md` section "Inbox zero game"; note in `project.md`.

## WP-B: delete proposals

- Migration `019_delete_proposals.sql`: `delete_log(id INTEGER PRIMARY KEY, at INTEGER NOT NULL, gm_thrid INTEGER NOT NULL, from_addr TEXT NOT NULL, domain TEXT NOT NULL, group_key TEXT, list_id TEXT, category TEXT, container TEXT NOT NULL, opened INTEGER NOT NULL, age_secs INTEGER NOT NULL, via_proposal INTEGER NOT NULL DEFAULT 0)` + indexes on `from_addr`, `domain`, `group_key`, `list_id`; `proposal_verdict(key TEXT PRIMARY KEY, kind TEXT NOT NULL, keeps INTEGER NOT NULL, at INTEGER NOT NULL)` (kinds `thread`, `stack`, `from`, `list`, `domain`).
- New files: `server/src/proposals/mod.rs` (pure: `keys(facts)`, `score(stats) -> Option<Proposal{key, p, du, total}>`, `excluded(facts) -> Option<Reason>`), `server/src/db/delete_log.rs` (`record(conn, gm_thrid, now)`, `stats(conn, keys)`, `prune`, verdict CRUD), `server/src/web/proposal_routes.rs`, `server/src/web/proposal_templates.rs`, `web/src/proposals.ts`, `web/src/proposals.css`, `server/tests/delete_proposals.rs`, `server/examples/demo/proposals.rs`.
- Edited: `server/src/trash.rs::commit` (call `delete_log::record` after `claim`, before `purge`, only when `trash_dest IS NULL`), `web/routes.rs::container` (split rows, append section), `web/templates.rs` (`thread_list_in` takes an optional trailing `Markup`; no change to `list_items`).
- API: `GET /containers/{name}` gains `section.proposed` (rows carry `data-proposed`, evidence chip, Keep button); `GET /view/proposed` (all proposals by container + learned keys); `POST /proposals/trash` form `view=<container|all>&ids=..` -> server recomputes, trashes the intersection with `db::trash::trash` + `trash::schedule` (`via_proposal = 1`), JSON `{trashed:[ids]}`; `POST /proposals/keep` `thrid=` (thread verdict + key verdict, see r2); `POST /proposals/forget` `key=` (drops verdict and log rows of a key).
- UI: section head "To be deleted · n", buttons "Delete all" (confirm dialog with count, reuse `bulkAll` dialog) and "Keep all"; rows muted, strike-free, chip "9 of 10 deleted unopened"; toast with Undo (`untrashAll`). j/k move through the section like normal rows; `#` deletes one.
- Keys: `Shift D` delete all proposed in the list, `y` keep the focused proposed row, `g x` view `/view/proposed` (`#proposed`); palette "Delete all proposed", "Keep this mail", "To be deleted".
- Tests (first): `proposals` unit: thresholds, key order, each hard exclusion, sensitive-category bar, verdict off-times; `tests/delete_proposals.rs`: commit writes a log row and undo writes none, junk not logged, 5 unopened deletes of a sender make the 6th proposed in the bottom section, own / replied / human / labelled mail never proposed, `/proposals/trash` ignores a non-proposed id and queues `MoveOut` to Trash, Keep removes it and a second Keep silences the key.
- Mock: `demo/proposals.rs` seeds 40 `delete_log` rows (two senders, one stack, one list) and threads 370-379: 6 proposed (Feed 4, Records 2), 2 near misses (human sender, Finance below the bar).
- Docs: `workflow-api.md` section "Delete proposals" (model, exclusions, routes); note in `project.md`.
- Gaps (accepted): learning starts at deploy (Gmail Trash is not read); deletes done in Gmail itself are not learned; no section in overview / zen / search; undo window stays 10 s (then Gmail Trash).

## Order

Either first. If both land, the later one rebases the shared one-line edits. Run the CI steps of `AGENTS.md` and `node --test web/src/*.test.ts`.
