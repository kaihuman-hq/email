// HTTP back end, triage methods (spread into httpApi in http.ts).
import type { ApiTriage, Conditions, RuleInput } from './types';
import type { HttpCtx } from './http';

export function triage(ctx: HttpCtx): ApiTriage {
  const { call, qs, root } = ctx;
  const enc = encodeURIComponent;
  return {
    config: () => call('GET', '/config'),
    rsvp: (id, answer) => call('POST', `/threads/${id}/rsvp`, { answer }),
    agenda: (tzo, days) => call('GET', '/agenda' + qs({ tzo, days })),
    unsubscribe: (id) => call('POST', `/threads/${id}/unsubscribe`),
    attachmentUrl: (msg, n) => `${root}/messages/${msg}/attachments/${n}`,
    drafts: { list: () => call('GET', '/drafts') },
    uploadDel: (id) => call('DELETE', `/uploads/${enc(id)}`),
    ruleFromThread: (id) => call('GET', `/rules/from-thread/${id}`),
    rulePreview: (conditions: Conditions) => call('POST', '/rules/preview', { conditions }),
    ruleCreate: (input: RuleInput) => call('POST', '/rules', input),
    ruleApply: (id) => call('POST', `/rules/${enc(id)}/apply`),
    setCategory: (addr, category, domain) => call('PUT', '/senders/category', { addr, category, ...(domain ? { domain: true } : {}) }),
    senderCategory: (addr) => call('GET', '/senders/category' + qs({ addr })),
    searchGmail: (q) => call('GET', '/search' + qs({ q, gmail: 1 })),
  };
}
