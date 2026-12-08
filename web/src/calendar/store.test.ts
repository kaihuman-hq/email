import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createStore, monthKeys, type Fetcher } from './store.ts';
import type { CalEvent } from './types.ts';

const fx = JSON.parse(readFileSync(new URL('./fixture.json', import.meta.url), 'utf8')) as { events: CalEvent[] };
const T = (iso: string) => Date.parse(`${iso}Z`) / 1000;

function fake(events = fx.events) {
  const urls: string[] = [];
  const fetcher: Fetcher = async (url) => {
    urls.push(url);
    const q = new URL(url, 'http://x').searchParams;
    const from = Number(q.get('from'));
    const to = Number(q.get('to'));
    const evs = events.filter((e) => e.start_ts < to && e.end_ts > from);
    return { ok: true, status: 200, json: async () => ({ connected: true, writable: true, tz: 'Europe/Berlin', synced_at: 1, stale: false, events: evs }) };
  };
  return { urls, fetcher };
}

test('month keys', () => {
  assert.deepEqual(monthKeys(T('2026-11-30T00:00:00'), T('2027-01-04T00:00:00')), ['2026-11', '2026-12', '2027-01']);
  assert.deepEqual(monthKeys(T('2026-12-07T00:00:00'), T('2026-12-14T00:00:00')), ['2026-12']);
});

test('get fetches each month once and filters the range', async () => {
  const { urls, fetcher } = fake();
  let emits = 0;
  const s = createStore(fetcher, () => emits++);
  const week = await s.get(T('2026-12-14T00:00:00'), T('2026-12-21T00:00:00'));
  assert.ok(week.some((e) => e.id === 'evtrip'));
  assert.ok(!week.some((e) => e.id === 'evstandup'));
  await s.get(T('2026-12-01T00:00:00'), T('2026-12-08T00:00:00'));
  assert.equal(urls.length, 1);
  assert.equal(s.meta.writable, true);
  assert.ok(emits >= 1);
  await s.refresh(true);
  assert.match(urls[1]!, /fresh=1/);
});

test('apply and revert: create, update, delete', async () => {
  const { fetcher } = fake();
  const s = createStore(fetcher);
  await s.get(T('2026-12-01T00:00:00'), T('2026-12-31T00:00:00'));
  const up = { kind: 'update' as const, id: 'evlunch', patch: { summary: 'Brunch', start_ts: T('2026-12-18T10:00:00') } };
  s.apply(up);
  assert.equal(s.byId('evlunch')!.summary, 'Brunch');
  s.revert(up);
  assert.equal(s.byId('evlunch')!.summary, 'Lunch');
  const del = { kind: 'delete' as const, id: 'evlunch' };
  s.apply(del);
  assert.equal(s.byId('evlunch'), undefined);
  s.revert(del);
  assert.equal(s.byId('evlunch')!.summary, 'Lunch');
  const ne = { ...s.byId('evlunch')!, id: 'tmp1', summary: 'New' };
  const cr = { kind: 'create' as const, id: 'tmp1', event: ne };
  s.apply(cr);
  assert.equal(s.byId('tmp1')!.summary, 'New');
  s.revert(cr);
  assert.equal(s.byId('tmp1'), undefined);
});

test('a refetch drops events gone upstream; errors are kept short', async () => {
  let evs = fx.events;
  const s = createStore(async () => ({ ok: true, status: 200, json: async () => ({ connected: true, writable: false, events: evs }) }));
  await s.get(T('2026-12-01T00:00:00'), T('2026-12-02T00:00:00'));
  evs = evs.filter((e) => e.id !== 'evlunch');
  await s.refresh();
  assert.equal(s.byId('evlunch'), undefined);
  const bad = createStore(async () => ({ ok: false, status: 502, json: async () => ({ error: 'google' }) }));
  await bad.get(0, 10);
  assert.equal(bad.meta.error, 'google');
});
