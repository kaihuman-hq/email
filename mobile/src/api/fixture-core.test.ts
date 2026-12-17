import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createStore, type FixtureData } from './fixture-core.ts';
import type { ListPage, Home, ThreadDoc, Sender, SearchOut, Identity, View, Op } from './types.ts';

const j = (f: string) => JSON.parse(readFileSync(new URL(`../../fixtures/${f}.json`, import.meta.url), 'utf8'));
function data(): FixtureData {
  return {
    home: j('home') as Home,
    lists: { 'needs-answer': j('list-needs-answer'), feed: j('list-feed'), done: j('list-done') } as Partial<Record<View, ListPage>>,
    threads: [j('thread-1') as ThreadDoc],
    screener: j('screener') as { senders: Sender[] },
    search: j('search') as SearchOut,
    identities: j('identities') as { identities: Identity[] },
  };
}
const mk = () => createStore(data(), { now: () => 1797060000 }).api;
const ids = async (api: ReturnType<typeof mk>, v: View) => (await api.list(v)).items.map((i) => (i.t === 'thread' ? i.id : i.key));

test('done removes the row, undo puts it back at the same index', async () => {
  const api = mk();
  const before = await ids(api, 'needs-answer');
  const h0 = await api.home(0);
  const out = await api.actions([{ op: 'done', ids: ['1003'] }]);
  assert.equal(out.results[0].ok, true);
  const mid = await ids(api, 'needs-answer');
  assert.equal(mid.includes('1003'), false);
  assert.ok((await ids(api, 'done')).includes('1003'));
  assert.equal(out.counts['needs-answer'].total, h0.counts['needs-answer'].total - 1);
  assert.equal(out.counts.done.total, h0.counts.done.total + 1);
  assert.equal(out.open, h0.open - 1);
  assert.equal((await api.home(0)).handled_today, h0.handled_today + 1);
  await api.actions(out.results[0].undo!);
  assert.deepEqual(await ids(api, 'needs-answer'), before);
  const h1 = await api.home(0);
  assert.deepEqual(h1.counts, h0.counts);
  assert.equal(h1.handled_today, h0.handled_today);
  assert.equal(h1.open, h0.open);
});

test('done on a needs-you thread edits the home sections, undo restores them', async () => {
  const api = mk();
  const h0 = await api.home(0);
  const out = await api.actions([{ op: 'done', ids: ['1001', '1002'] }]);
  const h = await api.home(0);
  assert.equal(h.sections.find((s) => s.key === 'needs-you'), undefined);
  assert.equal(h.needs_you, 0);
  await api.actions(out.results.flatMap((r) => r.undo!));
  assert.deepEqual((await api.home(0)).sections, h0.sections);
  assert.equal((await api.home(0)).needs_you, h0.needs_you);
});

test('snooze leaves the list, shows in snoozed; undo restores', async () => {
  const api = mk();
  const before = await ids(api, 'needs-answer');
  const out = await api.actions([{ op: 'snooze', ids: ['1004'], until: 1797100000 }]);
  assert.equal((await ids(api, 'needs-answer')).includes('1004'), false);
  assert.deepEqual(await ids(api, 'snoozed'), ['1004']);
  assert.equal((await api.thread('1004')).thread.state.snoozed_until, 1797100000);
  await api.actions(out.results[0].undo!);
  assert.deepEqual(await ids(api, 'needs-answer'), before);
  assert.deepEqual(await ids(api, 'snoozed'), []);
});

test('trash and untrash; read / unread; flags', async () => {
  const api = mk();
  const before = await ids(api, 'feed');
  const t = await api.actions([{ op: 'trash', ids: ['2002'] }]);
  assert.equal((await ids(api, 'feed')).includes('2002'), false);
  await api.actions(t.results[0].undo!);
  assert.deepEqual(await ids(api, 'feed'), before);
  const r = await api.actions([{ op: 'read', ids: ['2001'] }]);
  assert.equal((await api.thread('2001')).thread.unread, false);
  assert.equal(r.counts.feed.unread, 1);
  await api.actions(r.results[0].undo!);
  assert.equal((await api.thread('2001')).thread.unread, true);
  const a = await api.actions([{ op: 'aside', ids: ['2001'], on: true }]);
  assert.deepEqual(await ids(api, 'set-aside'), ['2001']);
  await api.actions(a.results[0].undo!);
  assert.deepEqual(await ids(api, 'set-aside'), []);
});

test('move between containers and back', async () => {
  const api = mk();
  const before = await ids(api, 'needs-answer');
  const out = await api.actions([{ op: 'move', ids: ['1005'], to: 'waiting' }]);
  assert.deepEqual(await ids(api, 'waiting'), ['1005']);
  await api.actions(out.results[0].undo!);
  assert.deepEqual(await ids(api, 'needs-answer'), before);
  assert.deepEqual(await ids(api, 'waiting'), []);
  // done -> needs-answer (the app's "undone" in view done)
  await api.actions([{ op: 'move', ids: ['3001'], to: 'needs-answer' }]);
  assert.equal((await ids(api, 'needs-answer')).includes('3001'), true);
});

test('screen allow moves the sender threads to the target list; undo restores the sender', async () => {
  const api = mk();
  const h0 = await api.home(0);
  const out = await api.actions([{ op: 'screen', addr: 'hello@roastbean.example', decision: 'allow', target: 'feed' }]);
  assert.equal(out.results[0].ok, true);
  const s = await api.screener();
  assert.equal(s.senders.some((x) => x.addr === 'hello@roastbean.example'), false);
  const feed = await ids(api, 'feed');
  assert.ok(feed.includes('4001') && feed.includes('4002'));
  assert.equal((await api.home(0)).screener.senders, h0.screener.senders - 1);
  assert.equal(out.open, h0.open - 1);
  await api.actions(out.results[0].undo!);
  assert.equal((await api.screener()).senders[0].addr, 'hello@roastbean.example');
  assert.equal((await ids(api, 'feed')).includes('4001'), false);
});

test('screen block drops the threads', async () => {
  const api = mk();
  const out = await api.actions([{ op: 'screen', addr: 'events@citycoop.example', decision: 'block' }]);
  assert.equal(out.results[0].ok, true);
  assert.equal((await api.screener()).senders.length, 2);
  assert.equal((await ids(api, 'needs-answer')).includes('4003'), false);
});

test('stack_done removes the stack item; undo brings it back', async () => {
  const api = mk();
  const before = await ids(api, 'needs-answer');
  const first = (await api.list('needs-answer')).items.find((i) => i.t === 'stack');
  assert.ok(first && first.t === 'stack');
  const flat = await api.list('needs-answer', { stack: first.key });
  assert.equal(flat.items.length, first.n);
  const out = await api.actions([{ op: 'stack_done', key: first.key, from: 'needs-answer' }]);
  assert.equal(out.results[0].ok, true);
  assert.equal((await ids(api, 'needs-answer')).includes(first.key), false);
  await api.actions(out.results[0].undo!);
  assert.deepEqual(await ids(api, 'needs-answer'), before);
  const again = (await api.list('needs-answer')).items.find((i) => i.t === 'stack');
  assert.equal(again && again.t === 'stack' && again.n, first.n);
});

test('a failing op does not stop the next', async () => {
  const api = mk();
  const out = await api.actions([{ op: 'done', ids: ['nope'] }, { op: 'done', ids: ['1003'] }] as Op[]);
  assert.equal(out.results[0].ok, false);
  assert.equal(out.results[1].ok, true);
  assert.equal((await ids(api, 'needs-answer')).includes('1003'), false);
});

test('thread() synthesizes a doc for rows without one; search filters', async () => {
  const api = mk();
  const doc = await api.thread('1007');
  assert.equal(doc.messages.length, 1);
  assert.equal(doc.thread.id, '1007');
  assert.equal(doc.messages[0].text.length > 0, true);
  const res = await api.search('DINNER');
  assert.ok(res.items.some((t) => t.id === '1001'));
  assert.ok(res.items.every((t) => /dinner/i.test(t.subject + t.snippet + t.from.name + t.from.addr)));
  assert.equal((await api.search('')).items.length, (await api.search('')).items.length);
  await assert.rejects(api.thread('zzz'));
  const sent = await api.send({ from: 'a', to: ['b'], subject: 's', body: 'x', mode: 'new', quote: 'none', tzo: 0 });
  assert.equal(sent.undo_until, 1797060010);
});

test('an op the fixture does not know answers unknown_op, the rest of the batch still runs', async () => {
  const api = mk();
  const out = await api.actions([
    { op: 'teleport', ids: ['1003'] } as unknown as Op, // WP-M3 made the v2 ops (mute, …) real
    { op: 'frobnicate', ids: ['1003'] } as unknown as Op,
    { op: 'read', ids: ['1003'] },
  ]);
  assert.deepEqual(out.results[0], { ok: false, error: 'unknown_op' });
  assert.deepEqual(out.results[1], { ok: false, error: 'unknown_op' });
  assert.equal(out.results[2].ok, true);
});

test('views the fixture has no data for answer an empty page', async () => {
  const api = mk();
  const page = await api.list('spam');
  assert.deepEqual(page.items, []);
});

test('done completes a to-do (like desktop), undo makes it a to-do again', async () => {
  const api = mk();
  assert.deepEqual((await ids(api, 'todos')).length, 4);
  const out = await api.actions([{ op: 'done', ids: ['1006'] }]);
  assert.equal(out.results[0].ok, true);
  assert.equal((await ids(api, 'todos')).includes('1006'), false);
  assert.equal(out.counts.todos.total, 3);
  const undo = out.results[0].undo!;
  assert.ok(undo.some((o) => o.op === 'todo' && o.on === true));
  await api.actions(undo);
  assert.ok((await ids(api, 'todos')).includes('1006'));
  assert.equal((await api.home(0)).counts.todos.total, 4);
  assert.ok((await ids(api, 'needs-answer')).includes('1006'));
});
