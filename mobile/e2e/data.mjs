// Per-back-end data for flow.mjs: the mock demo's real /api/v1 (server) and the fixture back end
// ("Try the demo", ?demo=1; mobile/fixtures/*.json + src/api/fixture-*). Same steps, other names.
// Server values come from the mock demo seed (server/examples/demo/**), read with
//   curl -H 'Authorization: Bearer mock' http://127.0.0.1:8099/api/v1/<route>
export const DATA = {
  server: {
    swipe: 'Deploy to staging failed', //            needs-answer row (316)
    open: 'Contract draft v3', messages: '2 messages', // thread 10
    thread: { id: '11', subject: 'Dinner on Saturday?' }, // label / mute / remind / delete in / forward / reply / rule
    label: 'Travel', //                             thread 11 has none
    invite: '390', //                                "Invitation: Roadmap workshop", can answer
    attachment: { thread: '380', name: /^Invoice 2026-114\.pdf, PDF/, url: /\/api\/v1\/messages\/[^/]+\/attachments\/0$/ },
    project: { name: 'Acme relaunch', url: /p=Acme(%20|\+)relaunch/ },
    rules: { toggle: 'Newsletters → Feed', down: 'Newsletters → Feed', edit: 'Receipts', del: 'Newsletters → Feed' },
    outbox: { failed: 'Floor plan, second draft', sentNow: 'Follow-up on the proposal' },
    zero: { rules: true, suggest: { thread: '9941', view: 'needs-answer', verb: 'Done' }, screenerSuggest: true }, // demo seed: zero_sweep.rs (9941), Screener: demo.rs thread 2
  },
  demo: {
    swipe: 'Invoice 2026-114 and the revised quote', // 1002, third row
    open: 'Dinner on Friday?', messages: '3 messages', // 1001
    thread: { id: '1001', subject: 'Dinner on Friday?' },
    label: 'Receipts',
    invite: '1012',
    attachment: { thread: '1012', name: /^agenda\.pdf, PDF/, url: /attachment-5101-1/ },
    project: { name: 'Acme', url: /p=Acme/ },
    rules: { toggle: 'CI noise', down: 'Newsletters to Feed', edit: 'Old receipts', del: 'Acme threads' },
    outbox: { failed: 'Contract draft', sentNow: 'Re: Q1 plan' },
    zero: { rules: true, suggest: { thread: '2001', view: 'feed', verb: 'Done' }, screenerSuggest: true }, // fixture-zero-core.ts
  },
};
