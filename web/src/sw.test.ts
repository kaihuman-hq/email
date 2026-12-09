// Web Push path without FCM: run public/sw.js in a vm with a fake service-worker scope and deliver a
// `push` event. Covers: pending fetch with `since`, one notification per pending item (max 3), the generic
// note when the fetch fails or is empty, nothing shown while a window is focused, notificationclick routing.
import test from 'node:test';
import assert from 'node:assert/strict';

// Objects built inside the vm have another realm's prototypes: compare their JSON.
const same = (a: unknown, b: unknown) => assert.equal(JSON.stringify(a), JSON.stringify(b));
import { readFileSync } from 'node:fs';
import vm from 'node:vm';

type Handler = (e: unknown) => void;
function boot(opts: { pending?: unknown; fetchFails?: boolean; focused?: boolean; clients?: { focus: () => Promise<void>; postMessage: (m: unknown) => void }[] } = {}) {
  const handlers: Record<string, Handler> = {};
  const shown: { title: string; o: Record<string, unknown> }[] = [];
  const fetched: string[] = [];
  const opened: string[] = [];
  const self = {
    addEventListener: (t: string, h: Handler) => { handlers[t] = h; },
    skipWaiting: () => undefined,
    clients: {
      claim: () => undefined,
      matchAll: async () => (opts.focused ? [{ visibilityState: 'visible', focused: true }] : opts.clients ?? []),
      openWindow: async (u: string) => { opened.push(u); },
    },
    registration: { showNotification: async (title: string, o: Record<string, unknown>) => { shown.push({ title, o }); } },
  };
  const ctx = vm.createContext({
    self, Date, Math, Array, Promise, String, encodeURIComponent,
    fetch: async (u: string) => {
      fetched.push(u);
      if (opts.fetchFails) throw new Error('offline');
      return { ok: true, json: async () => opts.pending ?? [] };
    },
  });
  vm.runInContext(readFileSync(new URL('../public/sw.js', import.meta.url), 'utf8'), ctx);
  const push = async () => {
    let p: Promise<unknown> = Promise.resolve();
    handlers.push({ waitUntil: (x: Promise<unknown>) => { p = x; } });
    await p;
  };
  const click = async (data: unknown) => {
    let p: Promise<unknown> = Promise.resolve();
    let closed = false;
    handlers.notificationclick({ notification: { close: () => { closed = true; }, data }, waitUntil: (x: Promise<unknown>) => { p = x; } });
    await p;
    return closed;
  };
  return { push, click, shown, fetched, opened };
}

test('push fetches /notify/pending with a recent since and shows each item', async () => {
  const w = boot({ pending: [{ id: 1, title: 'Ana', body: 'Hi', thrid: 7 }, { id: 2, title: 'Bo', body: 'Yo' }] });
  await w.push();
  assert.equal(w.fetched.length, 1);
  assert.match(w.fetched[0], /^\/notify\/pending\?since=\d+$/);
  const since = Number(w.fetched[0].split('=')[1]);
  assert.ok(Math.abs(Date.now() / 1000 - 120 - since) < 5);
  assert.deepEqual(w.shown.map((s) => s.title), ['Ana', 'Bo']);
  assert.equal(w.shown[0].o.tag, 'thr-7');
  assert.equal(w.shown[1].o.tag, 'note-2');
  same(w.shown[0].o.data, { thrid: '7' });
});

test('push shows at most 3 notifications', async () => {
  const pending = [1, 2, 3, 4, 5].map((id) => ({ id, title: `n${id}`, body: '' }));
  const w = boot({ pending });
  await w.push();
  assert.equal(w.shown.length, 3);
});

test('push with an empty answer or a failed fetch shows the generic note', async () => {
  for (const o of [{ pending: [] }, { fetchFails: true }]) {
    const w = boot(o);
    await w.push();
    assert.deepEqual(w.shown.map((s) => [s.title, s.o.tag]), [['New mail', 'push']]);
  }
});

test('push stays silent while a window is focused (no fetch either)', async () => {
  const w = boot({ focused: true, pending: [{ id: 1, title: 'x', body: '' }] });
  await w.push();
  assert.equal(w.shown.length, 0);
  assert.equal(w.fetched.length, 0);
});

test('notificationclick focuses a window and sends the thread, or opens one', async () => {
  const msgs: unknown[] = [];
  let focused = 0;
  const w = boot({ clients: [{ focus: async () => { focused++; }, postMessage: (m) => msgs.push(m) }] });
  assert.equal(await w.click({ thrid: '9' }), true);
  assert.equal(focused, 1);
  same(msgs, [{ type: 'open-thread', thrid: '9' }]);
  const none = boot();
  await none.click({ thrid: '9' });
  assert.deepEqual(none.opened, ['/?open=9']);
  const plain = boot();
  await plain.click(null);
  assert.deepEqual(plain.opened, ['/']);
});
