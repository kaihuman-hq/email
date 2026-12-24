# Changelog

## unreleased

- Keelstack advice (2026-12-24): release builds use one codegen unit, clippy's perf group is denied, Fly concurrency limits are set, pnpm's one-day release age is stated in both workspaces, and delete-proposal domain keys match literally (no LIKE wildcards).
- Agent API: optional `[agent] enabled` MCP endpoint (`POST /mcp`, 18 tools: search, read, contacts, calendar, drafts, organize) with its own OAuth server for Claude.ai custom connectors and personal tokens, owner page `/security/agents` (clients, grants, pause, revoke, audit log), agent drafts the owner sends from the composer (no send path for agents), and the `email-agent` command line client.

- Phase 3 AI & calendar: optional `[ai]` (Anthropic Messages or OpenAI-compatible; defaults `claude-haiku-5-5` triage / `claude-opus-5-5` drafts) with background screener suggestions, reply drafts and structured extraction sent as kaihuman `extracted`, cached in `ai_cache` (migration 004); inline `.ics` invites stored at ingest with Accept/Maybe/Decline sending `METHOD:REPLY` through the outbox; optional `[calendar]` Google Calendar agenda strip. New fragments: `GET /threads/{id}/ai`, `POST /threads/{id}/ai/{triage,extract,draft}`, `GET /threads/{id}/ai/reply`, `GET /threads/{id}/invites`, `POST /invites/{msgid}/rsvp`, `GET /agenda`.
- Phase 2 workflow: Screener with sender, newsletter (List-Unsubscribe) hint, scope and bulk/sender-wide decisions; sender rules view (`GET /rules`, `DELETE /rules/{pattern}`); thread deep links render the full app shell; kaihuman badge links via `kaihuman.entity_url`; SSE live list/sidebar refresh keeping selection; undo toast follows outbox status; `e`/`w`/`p`/`r`/`x` act on the selected row; thread commands in the palette.
