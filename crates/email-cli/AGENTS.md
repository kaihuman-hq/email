# email-cli

Binary `email-agent`: MCP client (`POST /mcp`, tools in `docs/plans/agent-api-plan.md` section 2 / WP-C).
Token only from a 0600 file (`EMAIL_AGENT_TOKEN_FILE`), never argument or env value. URL `EMAIL_AGENT_URL`
(https, or http on loopback). No redirects, 10 MB answer cap, mail text escaped. Exit: 0 ok, 1 error,
2 usage/config, 3 = 401, 4 = 403, 5 = 429, 6 = 503. Tests: `tests/fake_mcp.rs` (std fake server).
