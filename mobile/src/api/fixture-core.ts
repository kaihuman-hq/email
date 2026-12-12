// Pure in-memory back end over fixture data. Step 0: reads only; ops are filled in by WP-M1.
import type { Api, ActionsOut, Home, ListPage, ThreadDoc, Sender, SearchOut, Identity, View, Op } from './types.ts';

export interface FixtureData {
  home: Home;
  lists: Partial<Record<View, ListPage>>;
  threads: ThreadDoc[];
  screener: { senders: Sender[] };
  search: SearchOut;
  identities: { identities: Identity[] };
}

export function createStore(data: FixtureData): { api: Api; data: FixtureData } {
  const empty: ListPage = { items: [], next: null, asof: '0', total: 0 };
  const ok = async <T,>(v: T) => v;
  const api: Api = {
    meta: () => ok({ api: 1, name: 'Demo', build: 'fixture', demo: true }),
    pair: () => ok({ token: 'demo', device_id: 'demo' }),
    home: () => ok(data.home),
    list: (view) => ok(data.lists[view] ?? empty),
    screener: () => ok(data.screener),
    thread: async (id) => {
      const t = data.threads.find((d) => d.thread.id === id);
      if (!t) throw new Error('not found');
      return t;
    },
    htmlUrl: () => 'about:blank',
    actions: (ops: Op[]) => ok<ActionsOut>({
      results: ops.map(() => ({ ok: true })), counts: data.home.counts,
      open: data.home.open, needs_you: data.home.needs_you,
    }),
    search: () => ok(data.search),
    send: () => ok({ outbox_id: 'demo', undo_until: Math.floor(Date.now() / 1000) + 10 }),
    cancelSend: () => ok(undefined),
    identities: () => ok(data.identities),
    draft: { get: () => ok(null), put: () => ok(undefined), del: () => ok(undefined) },
    upload: (name, type) => ok({ id: 'u1', name, type, size: 0 }),
    suggest: () => ok([]),
    prefs: () => ok({}),
    zeroTick: () => ok({}),
    device: { put: () => ok(undefined), del: () => ok(undefined) },
    events: () => () => {},
  };
  return { api, data };
}
