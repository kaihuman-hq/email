import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createStore, type FixtureData } from './fixture-core.ts';
import { demoHidden, demoSent } from './fixture-triage-core.ts';
import { currentSeed, setManageSeed } from './fixture-manage-core.ts';
import type { Config, ListPage, Home, ThreadDoc, Sender, SearchOut, Identity, View, Op } from './types.ts';

const j = (f: string) => JSON.parse(readFileSync(new URL(`../../fixtures/${f}.json`, import.meta.url), 'utf8'));
const NOW = 1797060000;
function data(): FixtureData {
  return {
    home: j('home') as Home,
    lists: { 'needs-answer': j('list-needs-answer'), feed: j('list-feed'), done: j('list-done') } as Partial<Record<View, ListPage>>,
    threads: [j('thread-1') as ThreadDoc, { ...(j('thread-html') as ThreadDoc), unsub: true }, j('thread-invite') as ThreadDoc],
    screener: j('screener') as { senders: Sender[] },
    search: j('search') as SearchOut,
    identities: j('identities') as { identities: Identity[] },
    config: j('config') as Config,
  };
}
const mk = () => createStore(data(), { now: () => NOW }).api;
type A = ReturnType<typeof mk>;
const ids = async (api: A, v: View, q = {}) => (await api.list(v as never, q)).items.map((i) => (i.t === 'thread' ? i.id : i.key));
const one = async (api: A, op: Op) => (await api.actions([op])).results[0]!;
/** Everything visible about the demo: every list, home counts, the thread docs. */
async function snap(api: A) {
  const out: Record<string, unknown> = { home: (await api.home(0)).counts };
  for (const v of ['needs-answer', 'feed', 'done', 'waiting', 'spam', 'trash', 'needs-you'] as const) out[v] = await ids(api, v as View);
  for (const id of ['1001', '1003', '2001', '1012']) out[id] = await api.thread(id);
  return out;
}
async function roundTrip(op: Op) {
  const api = mk();
  const before = await snap(api);
  const r = await one(api, op);
  assert.equal(r.ok, true, `${op.op}: ${r.error}`);
  assert.notDeepEqual(await snap(api), before, `${op.op} changed nothing`);
  assert.ok(r.undo?.length, `${op.op} has undo`);
  const out = await api.actions(r.undo!);
  assert.ok(out.results.every((x) => x.ok));
  assert.deepEqual(await snap(api), before, `${op.op} undo restores`);
}

test('the invite thread is placed in its list', async () => {
  assert.ok((await ids(mk(), 'needs-answer')).includes('1012'));
});

for (const op of [
  { op: 'mute', ids: ['1003'], on: true },
  { op: 'remind', ids: ['1003', '1001'], at: NOW + 86400 },
  { op: 'label', ids: ['1003', '1001'], add: ['Receipts'], remove: [] },
  { op: 'project', ids: ['1003'], add: ['Acme'], remove: [] },
  { op: 'project', ids: ['1012'], add: [], remove: ['Acme'] },
  { op: 'delete_after', ids: ['1003'], days: 30 },
  { op: 'spam', ids: ['2002'] },
  { op: 'needs', ids: ['1001'], on: false },
  { op: 'stack_move', key: 'gh:kaihuman/mail', from: 'needs-answer', to: 'feed' },
] as Op[]) test(`op ${op.op} and its undo`, () => roundTrip(op));

test('label: a mixed selection undoes per thread', async () => {
  const api = mk();
  await one(api, { op: 'label', ids: ['1001'], add: ['A'], remove: [] });
  const before = await snap(api);
  const r = await one(api, { op: 'label', ids: ['1001', '1003'], add: ['A'], remove: [] });
  assert.deepEqual(r.undo, [{ op: 'label', ids: ['1003'], add: [], remove: ['A'] }]);
  await api.actions(r.undo!);
  assert.deepEqual(await snap(api), before);
});

test('label refusals: app labels', async () => {
  const api = mk();
  for (const l of ['To do', 'Muted', 'Projects/Acme', 'Delete/2026-12-24', 'Size/1MB+']) {
    assert.deepEqual(await one(api, { op: 'label', ids: ['1001'], add: [l], remove: [] }), { ok: false, error: 'bad_label' });
  }
});

test('remind in the past and delete_after out of range are refused', async () => {
  const api = mk();
  assert.equal((await one(api, { op: 'remind', ids: ['1001'], at: NOW - 5 })).error, 'bad_time');
  assert.equal((await one(api, { op: 'delete_after', ids: ['1001'], days: 4000 })).error, 'bad_days');
  assert.equal((await one(api, { op: 'stack_move', key: 'gh:kaihuman/mail', from: 'needs-answer', to: 'needs-answer' })).ok, false);
});

test('delete_after: date set, change restores the old date on undo', async () => {
  const api = mk();
  await one(api, { op: 'delete_after', ids: ['1001'], days: 7 });
  assert.equal((await api.thread('1001')).thread.state.delete_on, '2026-12-19');
  const r = await one(api, { op: 'delete_after', ids: ['1001'], days: 0 });
  assert.equal((await api.thread('1001')).thread.state.delete_on, undefined);
  await api.actions(r.undo!);
  assert.equal((await api.thread('1001')).thread.state.delete_on, '2026-12-19');
});

test('views: spam, needs-you, label, project', async () => {
  const api = mk();
  await one(api, { op: 'spam', ids: ['2002'] });
  assert.deepEqual(await ids(api, 'spam' as View), ['2002']);
  assert.ok((await ids(api, 'needs-you' as View)).includes('1001'));
  await one(api, { op: 'label', ids: ['1003'], add: ['Travel'], remove: [] });
  assert.deepEqual(await ids(api, 'label' as View, { l: 'Travel' }), ['1003']);
  assert.deepEqual(await ids(api, 'project' as View, { p: 'Acme' }), ['1012']);
  await one(api, { op: 'trash', ids: ['1003'] });
  assert.deepEqual(await ids(api, 'trash' as View), ['1003']);
});

test('rsvp moves to Done, the move undo puts it back, the answer stays', async () => {
  const api = mk();
  const out = await api.rsvp('1012', 'yes');
  assert.deepEqual(out, { answer: 'yes', via: 'mail', moved: { from: 'needs-answer', to: 'done' } });
  assert.ok((await ids(api, 'done')).includes('1012'));
  await api.actions([{ op: 'move', ids: ['1012'], to: 'needs-answer', always: false }]);
  assert.ok((await ids(api, 'needs-answer')).includes('1012'));
  assert.equal((await api.thread('1012')).invite?.answer, 'yes');
  await one(api, { op: 'done', ids: ['1012'] });
  assert.equal((await api.rsvp('1012', 'no')).moved, null);
  await assert.rejects(api.rsvp('1001', 'yes'));
});

test('unsubscribe moves to Done once', async () => {
  const api = mk();
  assert.deepEqual(await api.unsubscribe('2001'), { method: 'post', moved_to: 'done' });
  assert.ok((await ids(api, 'done')).includes('2001'));
  await assert.rejects(api.unsubscribe('2001'));
});

test('rule from mail: sender checked only; preview == apply set; apply labels', async () => {
  const api = mk();
  const ft = await api.ruleFromThread('1001');
  assert.deepEqual(ft.candidates.filter((c) => c.checked).map((c) => c.id), ['sender']);
  const cs = { match: 'all' as const, conditions: [ft.candidates[0]!.condition] };
  const pv = await api.rulePreview(cs);
  assert.equal(pv.n, 1);
  const rule = await api.ruleCreate({ name: 'Mara', enabled: true, conditions: cs, actions: [{ type: 'add_label', label: 'Friends' }] });
  const ap = await api.ruleApply(rule.id);
  assert.deepEqual(ap, pv);
  assert.deepEqual((await api.thread('1001')).thread.labels, ['Friends']);
  await assert.rejects(api.ruleCreate({ name: '', enabled: true, conditions: cs, actions: [] }));
});

test('config: fixture labels plus live ones, no app labels', async () => {
  const api = mk();
  await one(api, { op: 'label', ids: ['1001'], add: ['Fresh'], remove: [] });
  const c = await api.config();
  assert.ok(c.labels.some((l) => l.name === 'Receipts'));
  assert.ok(c.labels.some((l) => l.name === 'Fresh' && l.n === 1));
  assert.equal(c.kaihuman_url, 'https://app.kaihuman.com');
});

test('agenda lists the invite', async () => {
  const a = await mk().agenda(-60, 14);
  assert.equal(a.connected, true);
  assert.ok(a.items.some((i) => i.title === 'Design review'));
  assert.deepEqual(a.items.map((i) => i.start), a.items.map((i) => i.start).sort((x, y) => x - y));
});

test('mute: undo keeps a thread that was muted before muted', async () => {
  const api = mk();
  await one(api, { op: 'mute', ids: ['1003'], on: true });
  const r = await one(api, { op: 'mute', ids: ['1003', '1001'], on: true });
  await api.actions(r.undo!);
  assert.equal((await api.thread('1003')).thread.state.muted, true);
  assert.equal((await api.thread('1001')).thread.state.muted, false);
  assert.ok((await ids(api, 'needs-answer')).includes('1001'));
});

test('label: removing one of several and undo restores the exact array', async () => {
  const api = mk();
  await one(api, { op: 'label', ids: ['1001'], add: ['Beta', 'Alpha', 'Gamma'], remove: [] });
  const before = (await api.thread('1001')).thread.labels;
  const r = await one(api, { op: 'label', ids: ['1001'], add: [], remove: ['Alpha'] });
  await api.actions(r.undo!);
  assert.deepEqual((await api.thread('1001')).thread.labels, before);
  assert.deepEqual(before, [...before].sort());
});

test('remind: undo restores an old time that has passed meanwhile', async () => {
  let now = NOW;
  const api = createStore(data(), { now: () => now }).api;
  await one(api, { op: 'remind', ids: ['1001'], at: NOW + 100 });
  const r = await one(api, { op: 'remind', ids: ['1001'], at: NOW + 86400 });
  now = NOW + 200;
  const out = await api.actions(r.undo!);
  assert.ok(out.results.every((x) => x.ok), JSON.stringify(out.results));
  assert.equal((await api.thread('1001')).thread.state.remind_at, NOW + 100);
  assert.equal((await one(api, { op: 'remind', ids: ['1001'], at: NOW + 150 })).error, 'bad_time');
});

test('demo spam and trash: seeded items show, Not spam / Restore bring them back', async () => {
  const api = createStore({ ...data(), hidden: demoHidden(NOW) }, { now: () => NOW }).api;
  const spam = await ids(api, 'spam');
  const trash = await ids(api, 'trash');
  assert.ok(spam.length >= 1 && trash.length >= 1, `${spam} / ${trash}`);
  assert.ok(!(await ids(api, 'needs-answer')).includes(spam[0]!));
  assert.equal((await one(api, { op: 'not_spam', ids: [spam[0]!] })).ok, true);
  assert.equal((await ids(api, 'spam')).includes(spam[0]!), false);
  assert.equal((await one(api, { op: 'untrash', ids: [trash[0]!] })).ok, true);
  assert.equal((await ids(api, 'trash')).includes(trash[0]!), false);
  const t = (await api.thread(trash[0]!)).thread;
  assert.ok((await ids(api, t.container as View)).includes(trash[0]!));
});

test('demo sent: newest sent first, recipients on rows and in the doc, Delete removes', async () => {
  const api = createStore({ ...data(), sent: demoSent(NOW) }, { now: () => NOW }).api;
  const page = await api.list('sent' as never, {});
  const ts = page.items.filter((i) => i.t === 'thread');
  assert.ok(ts.length >= 3, String(ts.length));
  assert.equal(page.total, ts.length);
  for (let i = 1; i < ts.length; i++) assert.ok(ts[i - 1]!.at >= ts[i]!.at);
  for (const t of ts) { assert.ok(t.from.mine); assert.ok((t.to ?? []).length >= 1, t.id); }
  const first = ts[0]!;
  const doc = await api.thread(first.id);
  assert.deepEqual(doc.messages[0]!.to, first.to!.map((w) => w.addr));
  assert.equal((await one(api, { op: 'trash', ids: [first.id] })).ok, true);
  assert.equal((await ids(api, 'sent' as View)).includes(first.id), false);
  // Not in any container list.
  assert.equal((await ids(api, 'done')).includes(first.id), false);
});

test('agenda also lists the home agenda events', async () => {
  const api = mk();
  const h = await api.home(0);
  const a = await api.agenda(0, 31);
  for (const e of h.agenda) assert.ok(a.items.some((x) => x.title === e.title && x.start === e.start), e.title);
});

test('senderCategory reads what setCategory stored', async () => {
  const api = mk();
  assert.deepEqual(await api.senderCategory('a@shop.example'), { source: 'none' });
  await api.setCategory('A@shop.example', 'shopping');
  assert.deepEqual(await api.senderCategory('a@SHOP.example'), { category: 'shopping', source: 'manual' });
});

test('config sends the dev label; config labels hide it', async () => {
  const api = createStore({ ...data(), config: { ...(j('config') as Config), dev_label: 'Code' } }, { now: () => NOW }).api;
  await one(api, { op: 'label', ids: ['1001'], add: ['Code', 'Receipts'], remove: [] });
  const c = await api.config();
  assert.equal(c.dev_label, 'Code');
  assert.equal(c.labels.some((l) => l.name === 'Code'), false);
});

test('resend round trip: send with resend_of takes the failed row, undo puts it back', async () => {
  setManageSeed({ ...currentSeed(), outbox: j('outbox') });
  const api = mk();
  const failed = (await api.outbox.get()).failed[0]!;
  const pre = await api.outbox.resend(failed.id);
  const out = await api.send({ ...pre, resend_of: failed.id });
  assert.equal((await api.outbox.get()).failed.some((f) => f.id === failed.id), false);
  await assert.rejects(api.send({ ...pre, resend_of: failed.id }));
  await api.cancelSend(out.outbox_id);
  assert.equal((await api.outbox.get()).failed.some((f) => f.id === failed.id), true);
});

test('problems: home section counts failed sends and parked changes; retry / drop clear them', async () => {
  setManageSeed({ ...currentSeed(), outbox: j('outbox'), problems: [{ id: '7', kind: 'labels', add: ['Receipts'], remove: [], tries: 5, at: NOW, subject: 'Invoice' }] });
  const api = mk();
  const total = async () => (await api.home(0)).sections.find((s) => s.key === 'problems')?.total ?? 0;
  assert.equal(await total(), 2);
  const { items } = await api.syncProblem.list();
  assert.equal(items.length, 1);
  await api.syncProblem.retry('7');
  assert.equal((await api.syncProblem.list()).items.length, 0);
  assert.equal(await total(), 1);
  await assert.rejects(api.syncProblem.drop('7'));
  await api.outbox.discard((await api.outbox.get()).failed[0]!.id);
  assert.equal((await api.home(0)).sections.some((s) => s.key === 'problems'), false);
  setManageSeed({ ...currentSeed(), outbox: { scheduled: [], failed: [], unfiled: [] }, problems: [] });
});
