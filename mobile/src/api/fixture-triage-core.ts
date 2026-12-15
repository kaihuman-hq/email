// Fixture back end, triage part (pure). `triage(ctx)` is spread into the fixture Api; `listTriage`
// pages the v2 views; `applyTriage` runs the v2 ops (`Op2`) with exact undo and answers null for
// ops it does not know (fixture-core.ts then answers `unknown_op`).
import type {
  AgendaItem2, ApiTriage, Cond, Conditions, Config, Container, Id, ListPage, Op, OpResult, Rule, RuleInput, Thread,
  ThreadDoc, View2,
} from './types.ts';
import type { FixtureCtx } from './fixture-core.ts';
import { isAppLabel } from '../sheets/picker-core.ts';
import { deleteDate } from '../when-core.ts';
import { fromHome } from '../calendar/agenda-core.ts';

const clone = <T,>(v: T): T => JSON.parse(JSON.stringify(v)) as T;

export const DEFAULT_CONFIG: Config = {
  calendar: false, notify_scope: 'important', delete_after_days: [7, 30, 90], labels: [],
  categories: [['finance', 'Finance'], ['shopping', 'Shopping'], ['travel', 'Travel'], ['dev', 'Work & Dev'], ['social', 'Social'],
    ['news', 'Newsletters'], ['health', 'Health'], ['civic', 'Gov & Utilities'], ['personal', 'Personal'], ['other', 'Other']]
    .map(([id, label]) => ({ id: id!, label: label! })),
};

/** `replaced`: reminder times an op replaced (an undo may put one back after it passed). */
interface TState { rules: Rule[]; categories: Map<string, string>; replaced: Set<number> }
const states = new WeakMap<FixtureCtx, TState>();
function st(ctx: FixtureCtx): TState {
  let s = states.get(ctx);
  if (!s) { s = { rules: [], categories: new Map(), replaced: new Set() }; states.set(ctx, s); }
  return s;
}

const docEntry = (ctx: FixtureCtx, id: Id): ThreadDoc | undefined => ctx.data.threads.find((d) => d.thread.id === id);
const listedIds = (ctx: FixtureCtx): Set<string> => {
  const s = new Set<string>();
  for (const l of Object.values(ctx.data.lists)) for (const i of l?.items ?? []) s.add(i.t === 'thread' ? i.id : i.newest.id);
  return s;
};

/** Docs that no list holds (thread-invite.json) go into their container, so lists show them. */
function place(ctx: FixtureCtx) {
  const listed = listedIds(ctx);
  for (const d of ctx.data.threads) {
    const t = ctx.thread(d.thread.id);
    if (t && !listed.has(t.id) && t.container !== 'screener') ctx.moveTo(t.id, t.container);
  }
}

const hueOf = (s: string) => [...s].reduce((h, ch) => (h * 31 + ch.charCodeAt(0)) % 360, 7);

// ── Rule matcher (fixture only; the server has the real one) ─────────────────────
function fieldText(t: Thread, c: Cond): string[] {
  switch (c.field) {
    case 'from': return [t.from.addr, t.from.name];
    case 'subject': return [t.subject];
    case 'has_label': return t.labels;
    case 'group_key': return t.stack ? [t.stack.key] : [];
    default: return [];
  }
}
function test1(t: Thread, c: Cond): boolean {
  const texts = fieldText(t, c).map((x) => x.toLowerCase());
  const v = c.value.toLowerCase();
  let r: boolean;
  switch (c.op) {
    case 'is_empty': r = texts.every((x) => !x.trim()); break;
    case 'not_empty': r = texts.some((x) => x.trim() !== ''); break;
    case 'not_contains': r = texts.every((x) => !x.includes(v)); break;
    case 'equals': r = texts.some((x) => x === v); break;
    case 'starts_with': r = texts.some((x) => x.startsWith(v)); break;
    case 'ends_with': r = texts.some((x) => x.endsWith(v)); break;
    case 'regex': try { const re = new RegExp(c.value, 'i'); r = fieldText(t, c).some((x) => re.test(x)); } catch { r = false; } break;
    default: r = texts.some((x) => x.includes(v));
  }
  return c.negate ? !r : r;
}
export function matches(t: Thread, cs: Conditions): boolean {
  if (!cs.conditions.length) return false;
  return cs.match === 'any' ? cs.conditions.some((c) => test1(t, c)) : cs.conditions.every((c) => test1(t, c));
}

function live(ctx: FixtureCtx): Thread[] {
  return ctx.threads().filter((t) => !ctx.hiddenReason(t.id) && t.container !== 'screener').sort((a, b) => b.at - a.at);
}

/** Label and project arrays stay sorted, so an undo (remove + add back) restores them exactly. */
const byName = (v: string[]) => [...v].sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
function sortNames(t: Thread) {
  t.labels = byName(t.labels);
  if (t.projects) t.projects = byName(t.projects);
}

export function triage(ctx: FixtureCtx): ApiTriage {
  place(ctx);
  for (const t of ctx.threads()) sortNames(t);
  for (const d of ctx.data.threads) sortNames(d.thread);
  const s = st(ctx);
  const matched = (cs: Conditions) => live(ctx).filter((t) => matches(t, cs));
  return {
    config: async () => {
      const base = clone(ctx.data.config ?? DEFAULT_CONFIG);
      const counts = new Map<string, { n: number; unread: number }>();
      for (const t of live(ctx)) for (const l of t.labels) {
        if (isAppLabel(l, base.dev_label)) continue;
        const c = counts.get(l) ?? { n: 0, unread: 0 };
        c.n += 1; if (t.unread) c.unread += 1;
        counts.set(l, c);
      }
      for (const [name, c] of counts) {
        const known = base.labels.find((l) => l.name === name);
        if (known) { known.n = Math.max(known.n, c.n); known.unread = Math.max(known.unread, c.unread); }
        else base.labels.push({ name, hue: hueOf(name), ...c });
      }
      return base;
    },
    rsvp: async (id, answer) => {
      const d = docEntry(ctx, id);
      const t = ctx.thread(id);
      if (!d?.invite || !t || !d.invite.can_answer || d.invite.cancelled) throw new Error('cannot_answer');
      d.invite.answer = answer;
      let moved: { from: Container; to: Container } | null = null;
      if (t.container !== 'done' && !ctx.hiddenReason(id)) {
        moved = { from: t.container, to: 'done' };
        ctx.moveTo(id, 'done');
      }
      return { answer, via: 'mail', moved };
    },
    agenda: async (_tzo, days) => {
      const from = ctx.now() - 86400;
      const until = ctx.now() + Math.max(1, Math.min(31, days)) * 86400;
      const items: AgendaItem2[] = ctx.data.threads.flatMap((d) => (d.invite && !d.invite.cancelled && d.invite.end >= from && d.invite.start <= until
        ? [{ id: `inv${d.thread.id}`, start: d.invite.start, end: d.invite.end, all_day: d.invite.all_day, title: d.invite.title,
          ...(d.invite.where ? { where: d.invite.where } : {}), ...(d.invite.answer ? { answer: d.invite.answer } : {}) }]
        : []));
      // The home agenda (fixtures/home.json) is the demo calendar; invites come on top.
      for (const e of fromHome(ctx.data.home?.agenda ?? [])) if (e.end >= from && e.start <= until) items.push(e);
      return { connected: true, items: items.sort((a, b) => a.start - b.start) };
    },
    unsubscribe: async (id) => {
      const d = docEntry(ctx, id);
      if (!d?.unsub) throw new Error('no_unsubscribe');
      d.unsub = false;
      if (ctx.thread(id)?.container !== 'done') ctx.moveTo(id, 'done');
      return { method: 'post', moved_to: 'done' };
    },
    attachmentUrl: (msg, n) => `about:blank#attachment-${msg}-${n}`,
    drafts: { list: async () => [] },
    uploadDel: async () => undefined,
    ruleFromThread: async (id) => {
      const t = ctx.thread(id);
      if (!t) throw new Error('not found');
      const addr = t.from.addr.toLowerCase();
      const domain = addr.split('@')[1] ?? '';
      const subject = t.subject.replace(/^(re|fwd?):\s*/i, '');
      const candidates = [
        { id: 'sender', label: `Sender is ${addr}`, group: 'Sender', checked: true, condition: { field: 'from', op: 'equals', value: addr } as Cond },
        ...(domain ? [{ id: 'domain', label: `From domain ${domain}`, group: 'Sender', checked: false,
          condition: { field: 'from', op: 'ends_with', value: `@${domain}` } as Cond }] : []),
        ...(subject ? [{ id: 'subject', label: `Subject contains “${subject}”`, group: 'Subject', checked: false,
          condition: { field: 'subject', op: 'contains', value: subject } as Cond }] : []),
        ...(t.stack ? [{ id: 'stack', label: `In the stack ${t.stack.title}`, checked: false,
          condition: { field: 'group_key', op: 'equals', value: t.stack.key } as Cond }] : []),
      ];
      return {
        facts: { from_addr: addr, from_name: t.from.name, subject: t.subject, ...(t.stack ? { group_key: t.stack.key, group_title: t.stack.title } : {}) },
        candidates, name: t.from.name || addr,
      };
    },
    rulePreview: async (cs) => {
      const m = matched(cs);
      return { n: m.length, threads: m.slice(0, 50).map((t) => t.id) };
    },
    ruleCreate: async (input: RuleInput) => {
      if (!input.name.trim() || !input.conditions.conditions.length || !input.actions.length) throw new Error('bad_rule');
      const rule: Rule = { ...clone(input), id: String(s.rules.length + 1), position: s.rules.length };
      s.rules.push(rule);
      return clone(rule);
    },
    ruleApply: async (id) => {
      const rule = s.rules.find((r) => r.id === id);
      if (!rule) throw new Error('not found');
      const m = matched(rule.conditions);
      for (const t of m) for (const a of rule.actions) {
        if (a.type === 'add_label' && !t.labels.includes(a.label)) t.labels = byName([...t.labels, a.label]);
        else if (a.type === 'remove_label') t.labels = t.labels.filter((l) => l !== a.label);
        else if (a.type === 'archive' && t.container !== 'done') ctx.moveTo(t.id, 'done');
        else if (a.type === 'move' && t.container !== a.container) ctx.moveTo(t.id, a.container);
        else if (a.type === 'mark_read' && t.unread) { t.unread = false; ctx.count(t.container, 0, -1); }
        else if (a.type === 'set_needs_action') t.needs = a.value;
        else if (a.type === 'delete_after') t.state.delete_on = deleteDate(new Date(ctx.now() * 1000), a.days);
        else if (a.type === 'delete') ctx.hide(t.id, 'trash');
      }
      return { n: m.length, threads: m.slice(0, 50).map((t) => t.id) };
    },
    setCategory: async (addr, category) => {
      const k = addr.toLowerCase();
      if (category) s.categories.set(k, category); else s.categories.delete(k);
      return category ? { category, source: 'manual' } : { source: 'none' };
    },
    senderCategory: async (addr) => {
      const c = s.categories.get(addr.trim().toLowerCase());
      return c ? { category: c, source: 'manual' } : { source: 'none' };
    },
    searchGmail: async () => ({ items: [], next: null, notice: 'Gmail has nothing more for this search.' }),
  };
}

/** Undo ops grouped by a key of each thread's previous value. */
function grouped<K>(ts: Thread[], key: (t: Thread) => K, make: (k: K, ids: Id[]) => Op): Op[] {
  const g = new Map<string, { k: K; ids: Id[] }>();
  for (const t of ts) {
    const k = key(t);
    const sk = JSON.stringify(k);
    const e = g.get(sk) ?? { k, ids: [] };
    e.ids.push(t.id);
    g.set(sk, e);
  }
  return [...g.values()].map((e) => make(e.k, e.ids));
}

export function applyTriage(ctx: FixtureCtx, op: Op): OpResult | null {
  const fail = (error: string): OpResult => ({ ok: false, error });
  if (op.op === 'stack_move') {
    if (op.to === op.from) return fail('same_container');
    const ms = ctx.threads().filter((t) => t.stack?.key === op.key && t.container === op.from && !ctx.hiddenReason(t.id));
    if (!ms.length) return fail('unknown stack');
    for (const t of ms) ctx.moveTo(t.id, op.to);
    return { ok: true, undo: [{ op: 'move', ids: ms.map((t) => t.id).reverse(), to: op.from }] };
  }
  if (!['mute', 'needs', 'remind', 'label', 'project', 'delete_after', 'spam', 'not_spam'].includes(op.op) || !('ids' in op)) return null;
  const bad = op.ids.find((id) => !ctx.thread(id));
  if (bad !== undefined) return fail(`not found: ${bad}`);
  const ts = op.ids.map((id) => ctx.thread(id)!);
  switch (op.op) {
    case 'mute': {
      const was = grouped(ts, (t) => t.state.muted, (m, ids) => ({ op: 'mute', ids, on: m }));
      const back = grouped(ts, (t) => t.container, (c, ids) => ({ op: 'move', ids: ids.reverse(), to: c }));
      for (const t of ts) {
        t.state.muted = op.on;
        if (op.on && t.container !== 'done') ctx.moveTo(t.id, 'done');
      }
      return { ok: true, undo: [...was, ...back] };
    }
    case 'needs': {
      const undo = grouped(ts, (t) => t.needs, (was, ids) => ({ op: 'needs', ids, on: was }));
      for (const t of ts) t.needs = op.on;
      return { ok: true, undo };
    }
    case 'remind': {
      const replaced = st(ctx).replaced;
      if (op.at !== 0 && op.at <= ctx.now() && !replaced.has(op.at)) return fail('bad_time');
      for (const t of ts) if (t.state.remind_at) replaced.add(t.state.remind_at);
      const undo = grouped(ts, (t) => t.state.remind_at ?? 0, (at, ids) => ({ op: 'remind', ids, at }));
      for (const t of ts) { if (op.at) t.state.remind_at = op.at; else delete t.state.remind_at; }
      return { ok: true, undo };
    }
    case 'label':
    case 'project': {
      const names = [...op.add, ...op.remove];
      if (op.op === 'label' && names.some((n) => isAppLabel(n))) return fail('bad_label');
      if (op.op === 'project' && names.some((n) => n.includes('/') || !n.trim())) return fail('conflict');
      const get = (t: Thread) => (op.op === 'label' ? t.labels : t.projects ?? []);
      const set = (t: Thread, v: string[]) => {
        if (op.op === 'label') t.labels = v;
        else if (v.length) t.projects = v; else delete t.projects;
      };
      const diffs = ts.map((t) => {
        const cur = get(t);
        return { t, add: op.add.filter((n) => !cur.includes(n)), remove: op.remove.filter((n) => cur.includes(n)) };
      });
      for (const { t, add, remove } of diffs) set(t, byName([...get(t).filter((n) => !remove.includes(n)), ...add]));
      const undo = grouped(diffs.filter((d) => d.add.length || d.remove.length).map((d) => d.t),
        (t) => { const d = diffs.find((x) => x.t === t)!; return { add: d.add, remove: d.remove }; },
        (d, ids) => ({ op: op.op, ids, add: d.remove, remove: d.add }));
      return { ok: true, undo };
    }
    case 'delete_after': {
      if (!Number.isInteger(op.days) || op.days < 0 || op.days > 3650) return fail('bad_days');
      const undo = grouped(ts, (t) => t.state.delete_on ?? '', (was, ids) =>
        (was ? { op: 'delete_after', ids, days: 0, restore: was } : { op: 'delete_after', ids, days: 0 }));
      const day = op.days ? deleteDate(new Date(ctx.now() * 1000), op.days) : '';
      for (const t of ts) {
        const v = op.restore ?? day;
        if (v) t.state.delete_on = v; else delete t.state.delete_on;
      }
      return { ok: true, undo };
    }
    case 'spam': {
      const hit = ts.filter((t) => ctx.hiddenReason(t.id) !== 'spam');
      for (const t of hit) ctx.hide(t.id, 'spam');
      return { ok: true, undo: [{ op: 'not_spam', ids: hit.map((t) => t.id).reverse() }] };
    }
    case 'not_spam': {
      const hit = ts.filter((t) => ctx.hiddenReason(t.id) === 'spam');
      for (const t of hit) ctx.unhide(t.id);
      return { ok: true, undo: [{ op: 'spam', ids: hit.map((t) => t.id) }] };
    }
  }
  return null;
}

/** Pages of the v2 views (spam, trash, needs-you, label, project); null = not a v2 view. */
export function listTriage(ctx: FixtureCtx, view: View2, q: { after?: string; l?: string; p?: string }): ListPage | null {
  const pick: Record<string, (t: Thread) => boolean> = {
    spam: (t) => ctx.hiddenReason(t.id) === 'spam',
    trash: (t) => ctx.hiddenReason(t.id) === 'trash',
    'needs-you': (t) => !ctx.hiddenReason(t.id) && t.needs && t.container !== 'screener',
    sent: (t) => !ctx.hiddenReason(t.id) && t.from.mine && !!t.to?.length,
    label: (t) => !ctx.hiddenReason(t.id) && !!q.l && t.labels.includes(q.l),
    project: (t) => !ctx.hiddenReason(t.id) && !!q.p && (t.projects ?? []).includes(q.p),
  };
  const f = pick[view];
  if (!f) return null;
  const items = ctx.threads().filter(f).sort((a, b) => b.at - a.at);
  if (q.after) return { items: [], next: null, asof: '0', total: items.length };
  return clone({ items, next: null, asof: '0', total: items.length });
}

/** Demo Sent content ("Try the demo"): my own threads, in Done, that only the Sent view lists. */
export function demoSent(now: number): Thread[] {
  const me = { name: 'You', addr: 'me@kaihuman.example', mine: true, tile: { text: 'Y', ring: 'me' as const } };
  const who = (name: string, addr: string) => ({ name, addr, mine: false, tile: { text: name.charAt(0), hue: hueOf(addr), ring: 'mid' as const } });
  const t = (id: string, to: ReturnType<typeof who>[], subject: string, snippet: string, ago: number, n = 1): Thread => ({
    t: 'thread', id, subject, snippet, at: now - ago, unread: false, n, container: 'done', from: me, to,
    att: false, needs: false, labels: [], state: { todo: false, aside: false, muted: false },
  });
  return [
    t('9301', [who('Mara Lindqvist', 'mara@lindqvist.example')], 'Re: Dinner on Friday?', '7:30 works. I will bring dessert.', 40 * 60, 3),
    t('9302', [who('Jonas Hartmann', 'jonas@hartmann.example'), who('Priya Nair', 'priya@nair.example'), who('Leo Brandt', 'leo@brandt.example')],
      'Q1 planning notes', 'Attached the notes from today. Two open points at the end.', 20 * 3600),
    t('9303', [who('Landlord', 'office@hausverwaltung.example')], 'Heating in flat 4', 'The radiator in the kitchen stays cold since Monday.', 3 * 86400, 2),
  ];
}

/** Demo Spam / Trash content ("Try the demo"): threads no list holds, hidden with that reason. */
export function demoHidden(now: number): { spam: Thread[]; trash: Thread[] } {
  const t = (id: string, name: string, addr: string, subject: string, snippet: string, ago: number, container: Container): Thread => ({
    t: 'thread', id, subject, snippet, at: now - ago, unread: false, n: 1, container,
    from: { name, addr, mine: false, tile: { text: name.charAt(0), hue: hueOf(addr), ring: 'lo' } },
    att: false, needs: false, labels: [], state: { todo: false, aside: false, muted: false },
  });
  return {
    spam: [
      t('9101', 'Prize Desk', 'win@prizes.example', 'You have won a cruise', 'Claim your prize within 24 hours…', 3 * 3600, 'feed'),
      t('9102', 'Crypto Alerts', 'alerts@coinpump.example', 'This coin will 100x', 'Last chance to get in early…', 26 * 3600, 'feed'),
    ],
    trash: [
      t('9201', 'Old Newsletter', 'news@oldletter.example', 'Weekly digest #212', 'Ten links worth your time…', 5 * 3600, 'feed'),
      t('9202', 'Ines Weber', 'ines@weber.example', 'Lunch moved?', 'Can we do 13:00 instead…', 50 * 3600, 'done'),
    ],
  };
}
