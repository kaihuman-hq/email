# AI

## Server AI: optional worker, result cache, invite files, agenda

- Phase 3: AI (`triage/ai.rs`) is optional and never on the sync path (worker `run_worker` + on-demand routes, cache `ai_cache` keyed by latest gm_msgid); `.ics` text stored in `message_ics` at ingest (`ics.rs`), RSVP goes through the outbox; agenda in `calendar/`. Phase 3 routes/markup live in `web/ai_routes.rs` + `web/ai_templates.rs` (fragments render empty when the feature is off).
  Known gaps: RSVP `.ics` goes out as an attachment (Gmail applies it; Outlook wants an inline `text/calendar` alternative part, needs a `build_mime`/provider change); agenda "Today" uses the UTC date and events keep their own offsets.

## On-device AI (Gemini Nano): what it does and what it is too small for

- On-device AI (`web/src/local-ai/`, Chrome Gemini Nano; feature-detected, hidden when unavailable, nothing leaves the browser, download progress shown). Fits small models: short-context, constrained-output, low-stakes tasks. Shipped: thread TL;DR (Summarizer `tldr`), quick replies (Prompt API, JSON-schema constrained, 3 replies, click fills reply form), suggest existing label (Prompt API, `enum` of labels + `none`), compose Shorter/Friendlier/More formal (Rewriter, selection or whole draft, undo). Plain-words rules use a compact model format `{n,m,c:[[field,op,value]],a:["label:X","archive",...]}` (`local-ai/rule.ts`: `ruleRequest` builds system/prompt/schema, `normalize` also accepts the old object format, `compact` encodes a rule for refining; `promptJson` clones the base session per request). Not worth it on Nano: long-thread summaries beyond ~6k chars (we truncate newest-biased), factual extraction, free-form replies that must commit to dates/amounts, non-English. Candidates later: subject suggestion (Writer), proofread (Proofreader), translate (Translator).

## Describe a rule: on-device rule box

- AI rule box (on-device): `web/src/local-ai/ui.ts::enhanceRules` puts a "Describe a rule" box on top of `/smart-rules` (hidden without Nano); result = proposal card (rule-text sentence; Use rule fills the editor via `rule-preview`, Refine passes the prev draft, Discard). Uses `ruleRequest` from `local-ai/rule-req-shim.ts` (temporary; import from `./rule` after the rule.ts rewrite and delete the shim). E2e `web/e2e/ai-rule.mjs` (needs the new ops in `normalize`), screens `docs/design/rules/ai-rule-*.png`.
