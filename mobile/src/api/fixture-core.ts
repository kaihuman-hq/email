// Pure in-memory back end over fixture data: reads, and ops applied for real with exact undo.
import type {
  Api, ActionsOut, Config, Container, Counts, Home, ListPage, ThreadDoc, Sender, SearchOut, Identity, View, Op,
  OpResult, OpV1, Thread, Stack, Item, Section,
} from './types.ts';
import { applyTriage, listTriage, triage } from './fixture-triage-core.ts';
import { manage, putFailed, takeFailed } from './fixture-manage-core.ts';
import { applyZero, zero, zeroAfter } from './fixture-zero-core.ts';
import type { Failed } from './types-manage.ts';

export interface FixtureData {
  home: Home;
  lists: Partial<Record<View, ListPage>>;
  threads: ThreadDoc[];
  screener: { senders: Sender[] };
  search: SearchOut;
  identities: { identities: Identity[] };
  /** `GET /config` (WP-M3, fixtures/config.json). */
  config?: Config;
  /** Threads that start in Spam / Trash (no list holds them; `demoHidden` in fixture-triage-core.ts). */
  hidden?: { spam?: Thread[]; trash?: Thread[] };
  /** Threads only the Sent view lists (mine, with `to`; `demoSent` in fixture-triage-core.ts). */
  sent?: Thread[];
}

export type Reason = 'trash' | 'snooze' | 'blocked' | 'screener' | 'spam';

/** What fixture-triage-core.ts / fixture-manage-core.ts get: the data and the store's own moves. */
export interface FixtureCtx {
  data: FixtureData;
  now: () => number;
  /** A thread of the registry (shared with lists and sections: change it in place). */
  thread(id: string): Thread | undefined;
  threads(): Thread[];
  doc(id: string): ThreadDoc | undefined;
  moveTo(id: string, to: Container): void;
  hide(id: string, reason: Reason): void;
  unhide(id: string): void;
  hiddenReason(id: string): Reason | undefined;
  /** Change the counts of a view (`home.counts`). */
  count(view: string, dTotal: number, dUnread: number): void;
}

const V1_OPS = new Set<string>(['done', 'trash', 'untrash', 'read', 'unread', 'unsnooze', 'move', 'snooze', 'todo', 'aside',
  'screen', 'stack_done', 'stack_trash']);
interface Place { view: Container; index: number }
interface SecMem { key: Section['key']; index: number; secIndex: number; container: Container }

const clone = <T,>(v: T): T => JSON.parse(JSON.stringify(v)) as T;
const CONTAINERS: Container[] = ['screener', 'needs-answer', 'waiting', 'feed', 'paper-trail', 'done'];
const isContainer = (v: string): v is Container => (CONTAINERS as string[]).includes(v);

export function createStore(data: FixtureData, opts: { now?: () => number } = {}): { api: Api; data: FixtureData } {
  const now = opts.now ?? (() => Math.floor(Date.now() / 1000));
  const empty = (): ListPage => ({ items: [], next: null, asof: '0', total: 0 });
  const home = data.home;
  const reg = new Map<string, Thread>();
  const hidden = new Map<string, Reason>();
  const places = new Map<string, Place>();
  const secMem = new Map<string, SecMem>();
  const droppedSections = new Map<string, { section: Section; index: number }>();
  const doneToday = new Set<string>();
  const removedSenders = new Map<string, { sender: Sender; index: number; tile?: number }>();
  const members = new Map<string, Thread[]>(); // stack key -> live members, newest first
  const memberOf = new Map<string, string>(); // thread id -> stack key
  const detachedStacks = new Map<string, { item: Stack; index: number; view: Container }>();
  let outbox = 0;
  /** Sends that took a failed row ("Edit and resend"): undo puts the row back. */
  const resent = new Map<string, Failed>();

  const list = (v: Container): ListPage => (data.lists[v] ??= empty());
  for (const v of CONTAINERS) for (const it of list(v).items) {
    if (it.t === 'thread') reg.set(it.id, it);
    else {
      reg.set(it.newest.id, it.newest);
      const ms: Thread[] = [it.newest];
      for (let k = 1; k < it.n; k++) {
        ms.push({ ...clone(it.newest), id: `${it.newest.id}.${k}`, at: it.newest.at - k * 600,
          unread: k < it.unread, n: 1, stack: { key: it.key, title: it.title } });
        reg.set(`${it.newest.id}.${k}`, ms[k]);
      }
      ms[0].unread = it.unread > 0;
      members.set(it.key, ms);
      for (const m of ms) memberOf.set(m.id, it.key);
    }
  }
  for (const d of data.threads) if (!reg.has(d.thread.id)) reg.set(d.thread.id, d.thread);
  for (const t of data.sent ?? []) if (!reg.has(t.id)) reg.set(t.id, t);
  for (const reason of ['spam', 'trash'] as const) {
    for (const t of data.hidden?.[reason] ?? []) if (!reg.has(t.id)) { reg.set(t.id, t); hidden.set(t.id, reason); }
  }
  // sections share the registry objects
  for (const s of home.sections) s.items = s.items.map((i) => (i.t === 'thread' ? reg.get(i.id) ?? i : i));

  const count = (view: string, dTotal: number, dUnread: number) => {
    const c = (home.counts[view] ??= { total: 0, unread: 0 });
    c.total = Math.max(0, c.total + dTotal);
    c.unread = Math.max(0, c.unread + dUnread);
  };
  const counted = (t: Thread, sign: 1 | -1, view: string = t.container) => count(view, sign, t.unread ? sign : 0);

  const topIndex = (v: Container, id: string) => list(v).items.findIndex((i) => i.t === 'thread' && i.id === id);
  const stackIndex = (v: Container, key: string) => list(v).items.findIndex((i) => i.t === 'stack' && i.key === key);
  const insertAt = (v: Container, item: Item, place?: Place) => {
    const items = list(v).items;
    let at = place && place.view === v ? Math.min(place.index, items.length) : items.findIndex((i) => i.at < item.at);
    if (at < 0) at = items.length;
    items.splice(at, 0, item);
  };
  const refreshStack = (key: string) => {
    const ms = members.get(key) ?? [];
    for (const v of CONTAINERS) {
      const idx = stackIndex(v, key);
      if (idx < 0) continue;
      const st = list(v).items[idx] as Stack;
      if (ms.length === 0) {
        detachedStacks.set(key, { item: st, index: idx, view: v });
        list(v).items.splice(idx, 1);
      } else {
        st.n = ms.length; st.unread = ms.filter((m) => m.unread).length; st.newest = ms[0]; st.at = ms[0].at;
      }
      return;
    }
    const d = detachedStacks.get(key);
    if (d && ms.length) {
      d.item.n = ms.length; d.item.unread = ms.filter((m) => m.unread).length; d.item.newest = ms[0]; d.item.at = ms[0].at;
      list(d.view).items.splice(Math.min(d.index, list(d.view).items.length), 0, d.item);
      detachedStacks.delete(key);
    }
  };
  const stackView = (key: string): Container | null => {
    for (const v of CONTAINERS) if (stackIndex(v, key) >= 0) return v;
    return detachedStacks.get(key)?.view ?? null;
  };

  // Take a thread out of wherever it lives. `wasCounted`: it was in the counts of its container.
  function pull(id: string): { wasCounted: boolean } {
    const t = reg.get(id)!;
    if (hidden.has(id)) { const r = hidden.get(id)!; hidden.delete(id); return { wasCounted: r === 'snooze' ? false : false }; }
    const key = memberOf.get(id);
    const ms = key ? members.get(key) : undefined;
    if (key && ms && ms.includes(t)) {
      const view = stackView(key)!;
      places.set(id, { view, index: ms.indexOf(t) });
      members.set(key, ms.filter((m) => m !== t));
      refreshStack(key);
      return { wasCounted: true };
    }
    const idx = topIndex(t.container, id);
    if (idx >= 0) {
      places.set(id, { view: t.container, index: idx });
      list(t.container).items.splice(idx, 1);
      return { wasCounted: true };
    }
    return { wasCounted: false };
  }

  function sectionLeave(id: string, container: Container) {
    for (let si = 0; si < home.sections.length; si++) {
      const s = home.sections[si];
      const ii = s.items.findIndex((i) => i.t === 'thread' && i.id === id);
      if (ii < 0) continue;
      secMem.set(id, { key: s.key, index: ii, secIndex: si, container });
      s.items.splice(ii, 1); s.total = Math.max(0, s.total - 1);
      if (s.total === 0 || s.items.length === 0 && s.total === 0) {
        droppedSections.set(s.key, { section: s, index: si });
        home.sections.splice(si, 1);
      }
      return;
    }
  }
  function sectionReturn(t: Thread) {
    const m = secMem.get(t.id);
    if (!m || m.container !== t.container) return;
    secMem.delete(t.id);
    let s = home.sections.find((x) => x.key === m.key);
    if (!s) {
      const d = droppedSections.get(m.key);
      if (!d) return;
      s = d.section; droppedSections.delete(m.key);
      home.sections.splice(Math.min(m.secIndex, home.sections.length), 0, s);
    }
    s.items.splice(Math.min(m.index, s.items.length), 0, t);
    s.total += 1;
  }

  function attach(t: Thread) {
    const key = memberOf.get(t.id);
    if (key && stackView(key) === t.container && !(members.get(key) ?? []).includes(t)) {
      const ms = (members.get(key) ?? []).slice();
      const p = places.get(t.id);
      const at = p && p.view === t.container ? Math.min(p.index, ms.length) : ms.filter((m) => m.at > t.at).length;
      ms.splice(at, 0, t);
      members.set(key, ms);
      refreshStack(key);
    } else {
      insertAt(t.container, t, places.get(t.id));
    }
    places.delete(t.id);
    sectionReturn(t);
  }

  function hide(id: string, reason: Reason) {
    const t = reg.get(id)!;
    const { wasCounted } = pull(id);
    if (wasCounted) counted(t, -1);
    if (!secMem.has(id)) sectionLeave(id, t.container);
    hidden.set(id, reason);
    if (reason === 'snooze') count('snoozed', 1, 0);
  }
  function unhide(id: string) {
    const t = reg.get(id)!;
    const reason = hidden.get(id)!;
    hidden.delete(id);
    if (reason === 'snooze') { count('snoozed', -1, 0); delete t.state.snoozed_until; }
    counted(t, 1);
    attach(t);
  }
  function moveTo(id: string, to: Container) {
    const t = reg.get(id)!;
    const from = t.container;
    if (hidden.has(id)) {
      const reason = hidden.get(id)!;
      hidden.delete(id);
      if (reason === 'snooze') { count('snoozed', -1, 0); delete t.state.snoozed_until; }
    } else {
      const { wasCounted } = pull(id);
      if (wasCounted) counted(t, -1);
    }
    if (from !== to) sectionLeave(id, from);
    if (from === 'done' && to !== 'done' && doneToday.delete(id)) home.handled_today = Math.max(0, home.handled_today - 1);
    t.container = to;
    if (to === 'screener') {
      hidden.set(id, 'screener');
      const r = removedSenders.get(t.from.addr);
      if (r) {
        removedSenders.delete(t.from.addr);
        data.screener.senders.splice(Math.min(r.index, data.screener.senders.length), 0, r.sender);
        home.screener.senders += 1;
        if (r.sender.tile) home.screener.tiles.splice(Math.min(r.tile ?? 0, home.screener.tiles.length), 0, r.sender.tile);
        count('screener', 1, 1);
      }
      return;
    }
    counted(t, 1);
    attach(t);
  }

  const doc = (id: string): ThreadDoc | undefined => {
    const t = reg.get(id);
    if (!t) return undefined;
    const d = data.threads.find((x) => x.thread.id === id);
    if (d) {
      const messages = d.messages.map((m) => (t.unread ? m : { ...m, read: true }));
      return { ...d, thread: t, messages };
    }
    const me = data.identities.identities.find((i) => i.default) ?? data.identities.identities[0];
    return {
      thread: t,
      messages: [{
        id: `m${id}`, from: t.from, to: t.to?.length ? t.to.map((w) => w.addr) : [me?.addr ?? ''], cc: [], at: t.at, read: !t.unread, text: t.snippet,
        has_html: false, show_html: false, blocked_images: false, trackers: [], attachments: [],
      }],
      reply: { from: me?.addr ?? '', to: t.to?.length ? t.to.map((w) => w.addr) : [t.from.addr], cc: [], subject: /^re:/i.test(t.subject) ? t.subject : `Re: ${t.subject}` },
      unsub: false,
    };
  };

  const ctx: FixtureCtx = {
    data, now, thread: (id) => reg.get(id), threads: () => [...reg.values()], doc: (id) => doc(id),
    moveTo: (id, to) => moveTo(id, to), hide: (id, r) => hide(id, r), unhide: (id) => unhide(id),
    hiddenReason: (id) => hidden.get(id), count: (v, t, u) => count(v, t, u),
  };

  function apply(op0: Op): OpResult {
    const fail = (error: string): OpResult => ({ ok: false, error });
    if (!V1_OPS.has(op0.op)) return applyZero(ctx, op0) ?? applyTriage(ctx, op0) ?? fail('unknown_op');
    const op = op0 as OpV1;
    if (op.op === 'screen') {
      const idx = data.screener.senders.findIndex((s) => s.addr === op.addr);
      if (idx < 0) return fail('unknown sender');
      const sender = data.screener.senders[idx];
      data.screener.senders.splice(idx, 1);
      home.screener.senders = Math.max(0, home.screener.senders - 1);
      const ti = sender.tile ? home.screener.tiles.findIndex((x) => x.text === sender.tile.text && x.hue === sender.tile.hue) : -1;
      if (ti >= 0) home.screener.tiles.splice(ti, 1);
      count('screener', -1, -1);
      removedSenders.set(op.addr, { sender, index: idx, tile: ti >= 0 ? ti : undefined });
      const target: Container = op.target ?? 'needs-answer';
      const base = now();
      sender.thread_ids.forEach((id, i) => {
        const subj = sender.subjects[i] ?? sender.subjects[0] ?? '(no subject)';
        const t: Thread = reg.get(id) ?? {
          t: 'thread', id, subject: subj, snippet: subj, at: base - i * 60, unread: true, n: 1, container: 'screener',
          from: { name: sender.name, addr: sender.addr, mine: false, tile: sender.tile }, att: false, needs: false,
          labels: [], state: { todo: false, aside: false, muted: false },
        };
        reg.set(id, t);
        t.container = target;
        if (op.decision === 'allow') { counted(t, 1); places.delete(id); attach(t); }
        else hidden.set(id, 'blocked');
      });
      return { ok: true, undo: [{ op: 'move', ids: sender.thread_ids.slice(), to: 'screener' }] };
    }
    if (op.op === 'stack_done' || op.op === 'stack_trash') {
      const ms = members.get(op.key);
      if (!ms || ms.length === 0 || stackView(op.key) !== op.from) return fail('unknown stack');
      const ids = ms.map((m) => m.id);
      const rev = ids.slice().reverse();
      if (op.op === 'stack_done') {
        for (const id of ids) { moveTo(id, 'done'); doneToday.add(id); }
        home.handled_today += ids.length;
        return { ok: true, undo: [{ op: 'move', ids: rev, to: op.from }] };
      }
      for (const id of ids) hide(id, 'trash');
      return { ok: true, undo: [{ op: 'untrash', ids: rev }] };
    }
    const op1 = op as Exclude<OpV1, { op: 'screen' | 'stack_done' | 'stack_trash' }>;
    const bad = op1.ids.find((id) => !reg.has(id));
    if (bad !== undefined) return fail(`not found: ${bad}`);
    const ts = op1.ids.map((id) => reg.get(id)!);
    const grouped = <K extends string | boolean>(key: (t: Thread) => K, make: (k: K, ids: string[]) => Op): Op[] => {
      const g = new Map<K, string[]>();
      for (const t of ts) g.set(key(t), [...(g.get(key(t)) ?? []), t.id]);
      return [...g].map(([k, ids]) => make(k, ids.reverse())); // reverse: indexes come back in leave order
    };
    switch (op1.op) {
      case 'done': {
        const undo = grouped((t) => t.container, (c, ids) => ({ op: 'move', ids, to: c as Container }));
        // Done completes a to-do (desktop: To do complete = Done); undo makes it a to-do again.
        const todos = ts.filter((t) => t.state.todo).map((t) => t.id);
        if (todos.length) undo.push({ op: 'todo', ids: todos, on: true });
        for (const t of ts) {
          if (t.state.todo) { t.state.todo = false; count('todos', -1, 0); }
          moveTo(t.id, 'done'); if (undo.length) doneToday.add(t.id);
        }
        home.handled_today += ts.length;
        return { ok: true, undo };
      }
      case 'move': {
        const undo = grouped((t) => t.container, (c, ids) => ({ op: 'move', ids, to: c as Container }));
        for (const t of ts) { moveTo(t.id, op1.to); }
        return { ok: true, undo };
      }
      case 'trash': {
        for (const t of ts) hide(t.id, 'trash');
        return { ok: true, undo: [{ op: 'untrash', ids: op1.ids.slice().reverse() }] };
      }
      case 'untrash': {
        const gone = ts.filter((t) => hidden.get(t.id) === 'trash');
        for (const t of gone) unhide(t.id);
        return { ok: true, undo: [{ op: 'trash', ids: gone.map((t) => t.id) }] };
      }
      case 'read':
      case 'unread': {
        const unread = op1.op === 'unread';
        const changed = ts.filter((t) => t.unread !== unread);
        for (const t of changed) {
          t.unread = unread;
          if (!hidden.has(t.id)) count(t.container, 0, unread ? 1 : -1);
          const k = memberOf.get(t.id);
          if (k) refreshStack(k);
        }
        return { ok: true, undo: [{ op: unread ? 'read' : 'unread', ids: changed.map((t) => t.id) }] };
      }
      case 'snooze': {
        const undo = grouped((t) => String(t.state.snoozed_until ?? ''), (prev, ids) =>
          (prev ? { op: 'snooze', ids, until: Number(prev) } : { op: 'unsnooze', ids }));
        for (const t of ts) {
          if (hidden.get(t.id) !== 'snooze') hide(t.id, 'snooze');
          t.state.snoozed_until = op1.until;
        }
        return { ok: true, undo };
      }
      case 'unsnooze': {
        const snoozed = ts.filter((t) => hidden.get(t.id) === 'snooze');
        if (snoozed.length === 0) return fail('not snoozed');
        const undo = snoozed.map((t) => ({ op: 'snooze', ids: [t.id], until: t.state.snoozed_until ?? 0 }) as Op);
        for (const t of snoozed) unhide(t.id);
        return { ok: true, undo };
      }
      case 'todo':
      case 'aside': {
        const field = op1.op === 'todo' ? 'todo' : 'aside';
        const view = op1.op === 'todo' ? 'todos' : 'set-aside';
        const undo = grouped((t) => t.state[field], (was, ids) => ({ op: op1.op, ids, on: was }) as Op);
        for (const t of ts) {
          if (t.state[field] !== op1.on) count(view, op1.on ? 1 : -1, 0);
          t.state[field] = op1.on;
        }
        return { ok: true, undo };
      }
    }
  }

  const sortedBy = (f: (t: Thread) => boolean, key: (t: Thread) => number): Thread[] =>
    [...reg.values()].filter(f).sort((a, b) => key(b) - key(a));
  const visible = (t: Thread) => !hidden.has(t.id) || hidden.get(t.id) === 'snooze';

  const api: Api = {
    ...triage(ctx),
    ...manage(ctx),
    ...zero(ctx),
    meta: async () => ({ api: 1, name: 'Demo', build: 'fixture', demo: true }),
    pair: async () => ({ token: 'demo', device_id: 'demo' }),
    home: async () => clone(home),
    list: async (view, q = {}) => {
      if (q.stack) {
        const ms = members.get(q.stack) ?? [];
        return clone<ListPage>({ items: ms, next: null, asof: '0', total: ms.length });
      }
      if (view !== 'todos' && view !== 'set-aside' && view !== 'snoozed' && !isContainer(view)) {
        return listTriage(ctx, view, q) ?? empty();
      }
      if (q.after) return { items: [], next: null, asof: q.asof ?? '0', total: home.counts[view]?.total ?? 0 };
      if (isContainer(view)) {
        const p = list(view);
        return clone<ListPage>({ ...p, total: home.counts[view]?.total ?? p.total });
      }
      const items = view === 'todos' ? sortedBy((t) => t.state.todo && !hidden.has(t.id), (t) => t.at)
        : view === 'set-aside' ? sortedBy((t) => t.state.aside && !hidden.has(t.id), (t) => t.at)
          : sortedBy((t) => hidden.get(t.id) === 'snooze', (t) => -(t.state.snoozed_until ?? 0));
      return clone<ListPage>({ items, next: null, asof: '0', total: items.length });
    },
    screener: async () => clone(data.screener),
    thread: async (id) => {
      const d = doc(id);
      if (!d) throw new Error('not found');
      return clone(d);
    },
    htmlUrl: () => 'about:blank',
    actions: async (ops: Op[]) => {
      const base = (home.counts['needs-answer']?.total ?? 0) + (home.counts.screener?.total ?? 0);
      const results = ops.map((op) => {
        try { const r = apply(op); zeroAfter(ctx, op, r); return r; } catch (e) { return { ok: false, error: String(e) } as OpResult; }
      });
      home.open = Math.max(0, home.open + (home.counts['needs-answer']?.total ?? 0) + (home.counts.screener?.total ?? 0) - base);
      home.needs_you = home.sections.find((s) => s.key === 'needs-you')?.total ?? 0;
      return { results, counts: clone<Counts>(home.counts), open: home.open, needs_you: home.needs_you } as ActionsOut;
    },
    search: async (q) => {
      const needle = q.trim().toLowerCase();
      if (!needle) return clone(data.search);
      const items = sortedBy((t) => visible(t) && !hidden.has(t.id) &&
        `${t.subject} ${t.snippet} ${t.from.name} ${t.from.addr}`.toLowerCase().includes(needle), (t) => t.at)
        .map((t) => {
          const i = t.snippet.toLowerCase().indexOf(needle);
          const excerpt = i < 0 ? undefined
            : `${t.snippet.slice(0, i)}<mark>${t.snippet.slice(i, i + needle.length)}</mark>${t.snippet.slice(i + needle.length)}`;
          return { ...t, ...(excerpt ? { excerpt } : {}) };
        });
      return clone<SearchOut>({ items, next: null });
    },
    send: async (input) => {
      let taken: Failed | undefined;
      if (input.resend_of) {
        taken = takeFailed(ctx, input.resend_of);
        if (!taken) throw Object.assign(new Error('This failed send is gone'), { code: 'resend_gone' });
      }
      const id = `demo-${++outbox}`;
      if (taken) resent.set(id, taken);
      return { outbox_id: id, undo_until: now() + 10 };
    },
    cancelSend: async (id) => {
      const row = resent.get(id);
      if (row) { resent.delete(id); putFailed(ctx, row); }
    },
    identities: async () => clone(data.identities),
    draft: { get: async () => null, put: async () => undefined, del: async () => undefined },
    upload: async (name, type) => ({ id: 'u1', name, type, size: 0 }),
    suggest: async () => [],
    prefs: async () => ({}),
    zeroTick: async () => ({}),
    device: { put: async () => undefined, del: async () => undefined },
    events: () => () => {},
  };
  return { api, data };
}
