// Fixture back end, manage part (pure, in-memory; the seed comes from fixture-manage-data.ts).
// `manage(ctx)` is spread into the fixture Api; mutations persist within one store.
import type {
  Activity, ApiManage, Failed, Outbox, Prefs, PrefsPut, Project, ProjectContact, Resend, Rule, SenderRule, Signature,
  SyncProblem,
} from './types.ts';
import type { FixtureCtx } from './fixture-core.ts';

export interface ManageSeed {
  activity: Activity;
  projects: { items: Project[] };
  contacts: Record<string, ProjectContact[]>;
  rules: { smart: Rule[]; sender_total: number };
  senderRules: { items: SenderRule[]; next: string | null };
  outbox: Outbox;
  signatures: { items: Signature[] };
  /** Parked Gmail changes (`GET /sync/problems`). */
  problems?: SyncProblem[];
  /** Stored demo prefs (web: localStorage) and where a change goes. */
  prefs?: Prefs;
  savePrefs?: (p: Prefs) => void;
}

export const seedPrefs: Prefs = { after_send: 'stay', start: 'today', undo_seconds: 10, theme: 'system' };
const PREF_KEYS = new Set(['after_send', 'start', 'undo_seconds', 'theme', 'feed_expire_days', 'records_expire_days', 'sweep_at', 'tzo']);

const emptyActivity = (): Activity => ({
  heat: { first_day: '2025-01-01', days: [], levels: [] },
  report: {
    yesterday: { received: 0, sent: 0, rules: 0, archived: 0, deleted: 0, spam: 0, senders: 0, top: [] },
    week: { received: 0, sent: 0, rules: 0, archived: 0, deleted: 0, spam: 0, senders: 0, top: [] },
  },
  arrivals: [], rules: [],
});
const emptySeed = (): ManageSeed => ({
  activity: emptyActivity(), projects: { items: [] }, contacts: {}, rules: { smart: [], sender_total: 0 },
  senderRules: { items: [], next: null }, outbox: { scheduled: [], failed: [], unfiled: [] }, signatures: { items: [] },
});

let seed: ManageSeed = emptySeed();
export function setManageSeed(s: ManageSeed): void { seed = s; }
export function currentSeed(): ManageSeed { return seed; }

const clone = <T,>(v: T): T => JSON.parse(JSON.stringify(v)) as T;

/** The store's outbox, for the fixture send (`resend_of` takes a failed row, undo puts it back). */
const outboxes = new WeakMap<FixtureCtx, { take(id: string): Failed | undefined; put(row: Failed): void }>();
export const takeFailed = (ctx: FixtureCtx, id: string): Failed | undefined => outboxes.get(ctx)?.take(id);
export const putFailed = (ctx: FixtureCtx, row: Failed): void => outboxes.get(ctx)?.put(row);

const fail = (code: string, message = code): never => { throw Object.assign(new Error(message), { code }); };

export function manage(ctx: FixtureCtx, from: ManageSeed = currentSeed()): ApiManage {
  const s = clone(from);
  const prefs: Prefs = { ...clone(seedPrefs), ...(from.prefs ? clone(from.prefs) : {}) };
  const rules = (): Rule[] => s.rules.smart;
  const sorted = () => rules().sort((a, b) => a.position - b.position);
  const renumber = () => sorted().forEach((r, i) => { r.position = i; });
  const rule = (id: string): Rule => rules().find((r) => r.id === id) ?? fail('not_found', 'No such rule');
  const sameName = (a: string, b: string) => a.trim().toLowerCase() === b.trim().toLowerCase();
  const hue = (name: string) => [...name].reduce((h, c) => (h * 31 + c.charCodeAt(0)) % 360, 7);
  const outboxRow = (id: string) =>
    s.outbox.scheduled.find((r) => r.id === id) ?? s.outbox.failed.find((r) => r.id === id) ?? s.outbox.unfiled.find((r) => r.id === id);
  const drop = <T extends { id: string }>(a: T[], id: string) => { const i = a.findIndex((r) => r.id === id); if (i >= 0) a.splice(i, 1); };
  const problems: SyncProblem[] = clone(from.problems ?? []);
  // Today's Problems card: failed sends + parked changes, as the server's home counts them.
  const syncHome = () => {
    const home = ctx.data?.home;
    if (!home) return;
    const total = s.outbox.failed.length + problems.length;
    const i = home.sections.findIndex((x) => x.key === 'problems');
    if (total === 0) { if (i >= 0) home.sections.splice(i, 1); return; }
    if (i >= 0) home.sections[i]!.total = total;
    else home.sections.push({ key: 'problems', title: 'Problems', total, items: [] });
  };
  syncHome();
  outboxes.set(ctx, {
    take: (id) => {
      const i = s.outbox.failed.findIndex((r) => r.id === id);
      if (i < 0) return undefined;
      const [row] = s.outbox.failed.splice(i, 1);
      syncHome();
      return row;
    },
    put: (row) => { if (!s.outbox.failed.some((r) => r.id === row.id)) s.outbox.failed.push(row); syncHome(); },
  });
  const problem = (id: string) => {
    const i = problems.findIndex((p) => p.id === id);
    if (i < 0) fail('not_found', 'No such sync problem');
    problems.splice(i, 1);
    syncHome();
  };

  return {
    activity: async () => clone(s.activity),
    projects: {
      list: async () => clone(s.projects),
      create: async (name) => {
        const n = name.trim();
        if (!n) fail('bad_name', 'Give the project a name');
        if (s.projects.items.some((p) => sameName(p.name, n))) fail('conflict');
        const project: Project = { name: n, threads: 0, unread_threads: 0, contacts: 0, hue: hue(n), editable: true };
        s.projects.items.push(project);
        return { project: clone(project) };
      },
      rename: async (from, to) => {
        const p = s.projects.items.find((x) => x.name === from) ?? fail('not_found', 'No such project');
        const n = to.trim();
        if (!n) fail('bad_name', 'Give the project a name');
        if (s.projects.items.some((x) => x !== p && sameName(x.name, n))) fail('conflict');
        p.name = n;
        if (s.contacts[from]) { s.contacts[n] = s.contacts[from]; delete s.contacts[from]; }
        return { project: clone(p) };
      },
      contacts: async (p) => ({ items: clone(s.contacts[p] ?? []) }),
    },
    rules: {
      list: async () => ({ smart: clone(sorted()), sender_total: s.rules.sender_total }),
      update: async (id, input) => {
        const r = rule(id);
        r.name = input.name; r.enabled = input.enabled;
        r.conditions = clone(input.conditions); r.actions = clone(input.actions);
        return clone(r);
      },
      del: async (id) => { rule(id); s.rules.smart = rules().filter((r) => r.id !== id); renumber(); },
      state: async (id, st) => {
        const r = rule(id);
        if (st.enabled !== undefined) r.enabled = st.enabled;
        if (st.position !== undefined) {
          const rest = sorted().filter((x) => x !== r);
          rest.splice(Math.max(0, Math.min(st.position - 1, rest.length)), 0, r); // 1-based rank, as the server
          rest.forEach((x, i) => { x.position = i; });
        }
        return clone(r);
      },
    },
    senderRules: async (q) => {
      const t = (q ?? '').trim().toLowerCase();
      return { items: clone(s.senderRules.items.filter((r) => !t || r.addr.toLowerCase().includes(t))), next: null };
    },
    outbox: {
      get: async () => clone(s.outbox),
      sendNow: async (id) => { if (!s.outbox.scheduled.some((r) => r.id === id)) fail('not_found'); drop(s.outbox.scheduled, id); },
      discard: async (id) => { if (!s.outbox.failed.some((r) => r.id === id)) fail('not_found'); drop(s.outbox.failed, id); syncHome(); },
      refile: async (id) => { if (!s.outbox.unfiled.some((r) => r.id === id)) fail('not_found'); drop(s.outbox.unfiled, id); return { filed: true }; },
      resend: async (id) => {
        const r = outboxRow(id) ?? fail('not_found');
        const out: Resend = {
          from: ctx.data.identities.identities[0]?.addr ?? '', to: 'to' in r ? [...r.to] : [], subject: r.subject,
          body: '', mode: 'new', quote: 'none', tzo: 0, uploads: [],
        };
        return out;
      },
    },
    prefsPut: async (p: PrefsPut) => {
      for (const k of Object.keys(p)) if (!PREF_KEYS.has(k)) fail('bad_pref', `Unknown setting ${k}`);
      Object.assign(prefs, p);
      from.savePrefs?.(clone(prefs));
      return clone(prefs);
    },
    prefsGet: async () => clone(prefs),
    signatures: {
      list: async () => clone(s.signatures),
      put: async (addr, v) => {
        const sig: Signature = { addr, ...v };
        const i = s.signatures.items.findIndex((x) => x.addr === addr);
        if (i >= 0) s.signatures.items[i] = sig; else s.signatures.items.push(sig);
        return clone(sig);
      },
    },
    syncProblem: {
      list: async () => ({ items: clone(problems) }),
      retry: async (id) => problem(id), // due again: no longer parked
      drop: async (id) => problem(id),
    },
  };
}
