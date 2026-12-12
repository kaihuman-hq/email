# Home view + easy rules: plan

Integration branch `claude/blissful-bohr-2d8aor` (one PR). Two work packages, each on its own
branch off this one, merged back in order A, B.

Shared, already on the integration branch: migration 038 `rule_runs` (schema in the SQL file).
Migration numbers: WP-A may use 041+, WP-B owns 039 and 040.

## WP-A: easy rules + rule run log (branch `claude/home-rules-a`)

- New plain ops besides contains / equals / regex: `starts_with`, `ends_with`, `not_contains`,
  `is_empty` / `not_empty`, case-insensitive; serde names stable, old rules parse unchanged.
- Editor (`islands/rule-editor.ts`, rule-from-mail chips): plain sentences
  ("Subject starts with …", "From domain is …"), op picker without regex jargon, live preview of
  the rule as one readable sentence; regex stays as "advanced".
- Log every rule hit to `rule_runs` (ingest in `imap/sync.rs` around `smart::evaluate`, and
  `smart_rules::apply_to_existing`); prune rows older than 14 days (hourly, cheap).
- `db/rule_runs.rs`: `insert`, `list(since, until, rule_id?, limit, offset)`, `counts_by_rule`,
  `prune`. Page `GET /rules/runs` (filter by rule / day), linked from the rule editor.
- Tests first; API section in `docs/workflow-api.md`; one line in `docs/agents/project.md`.

## WP-B: Home view (branch `claude/home-rules-b`)

- New view `GET /home` (sidebar entry first, `g H`? pick a free chord, `#home`, palette, pref
  `start=home` option). Today view stays.
- Sections: (1) heat map of received mail per day, last 53 weeks, GitHub style, hover counts;
  (2) report yesterday vs last 7 days: received, sent, rules run, deleted, archived (Done),
  spam, unique senders, busiest hour, needs-answer open, top 5 senders with counts
  ("Show all" expands); (3) rule runs in detail (reads `rule_runs`, grouped by rule, expandable
  to the messages, link to thread); (4) arrival bar chart, toggle 24 h (hourly, default) / 7 d
  / 4 w (daily).
- Storage: migration 039 `arrival_hours(hour INTEGER PRIMARY KEY, n INTEGER)` filled by an
  insert trigger on `messages` (not backfill-blind: seed from `messages` once), rows older than
  28 days pruned; heat map reads daily counts from `messages` (indexed date) or a daily table.
  Migration 040 `action_days(day, kind, n)` counters for deleted / archived / spam, bumped where
  those actions are applied (`apply_container`, trash commit, spam).
- Look: use the frontend design skill + dataviz skill; tokens from `app.css` (light + dark);
  charts as server-rendered SVG + small chunk for toggles / tooltips (app.js budget 250 KB:
  keep it a lazy chunk). Mock data in `server/examples/demo/` so `DEMO_MOCK=1` shows a full page.
  Screens `docs/design/home/`.
