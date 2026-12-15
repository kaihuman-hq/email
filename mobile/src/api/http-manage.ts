// HTTP back end, manage methods (spread into httpApi in http.ts).
import type { Activity, ApiManage, Outbox, Prefs, Project, ProjectContact, Resend, Rule, SenderRule, Signature, SyncProblem } from './types';
import { ApiFailure, type HttpCtx } from './http';

const id = encodeURIComponent;

export function manage(ctx: HttpCtx): ApiManage {
  const { qs } = ctx;
  // A server without a route may answer its web page (200, text/html): a GET that is not JSON is
  // "not found", so screens show their error / fallback instead of reading fields of a string.
  const call = async <T,>(method: string, path: string, body?: unknown): Promise<T> => {
    const r = await ctx.call<T>(method, path, body);
    if (method === 'GET' && (typeof r !== 'object' || r === null)) throw new ApiFailure(404, 'not_found', `${path}: no JSON answer`);
    return r;
  };
  return {
    activity: (tzo, range) => call<Activity>('GET', '/activity' + qs({ tzo, range })),
    projects: {
      list: () => call<{ items: Project[] }>('GET', '/projects'),
      create: (name) => call<{ project: Project }>('POST', '/projects', { name }),
      rename: (from, to) => call<{ project: Project }>('POST', '/projects/rename', { from, to }),
      contacts: (p) => call<{ items: ProjectContact[] }>('GET', '/projects/contacts' + qs({ p })),
    },
    rules: {
      list: () => call<{ smart: Rule[]; sender_total: number }>('GET', '/rules'),
      update: (rid, input) => call<Rule>('PUT', `/rules/${id(rid)}`, input),
      del: (rid) => call<void>('DELETE', `/rules/${id(rid)}`),
      state: (rid, s) => call<Rule>('POST', `/rules/${id(rid)}/state`, s),
    },
    senderRules: (q, after) => call<{ items: SenderRule[]; next: string | null }>('GET', '/sender-rules' + qs({ q, after })),
    outbox: {
      get: () => call<Outbox>('GET', '/outbox'),
      sendNow: (oid) => call<void>('POST', `/outbox/${id(oid)}/send-now`),
      discard: (oid) => call<void>('POST', `/outbox/${id(oid)}/discard`),
      refile: (oid) => call<{ filed: boolean }>('POST', `/outbox/${id(oid)}/refile`),
      resend: (oid) => call<Resend>('GET', `/outbox/${id(oid)}/resend`),
    },
    prefsGet: () => call<Prefs>('GET', '/prefs.json'),
    prefsPut: (p) => call<Prefs>('PUT', '/prefs', p),
    signatures: {
      list: () => call<{ items: Signature[] }>('GET', '/signatures'),
      put: (addr, s) => call<Signature>('PUT', `/signatures/${id(addr)}`, s),
    },
    syncProblem: {
      list: () => call<{ items: SyncProblem[] }>('GET', '/sync/problems'),
      retry: (pid) => call<void>('POST', `/sync/problems/${id(pid)}/retry`),
      drop: (pid) => call<void>('DELETE', `/sync/problems/${id(pid)}`),
    },
  };
}
