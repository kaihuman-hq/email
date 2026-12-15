import { test } from 'node:test';
import assert from 'node:assert/strict';
import { fromHome, groupByDay } from './agenda-core.ts';
import type { AgendaItem2 } from '../api/types-triage.ts';

const ev = (id: string, start: number, all_day = false, end = start + 3600): AgendaItem2 => ({ id, start, end, all_day, title: id });
const u = (iso: string) => Date.parse(iso) / 1000;

test('groups, labels, ordering (all-day first, then start)', () => {
  const now = u('2025-12-15T08:00:00Z');
  const g = groupByDay([
    ev('late', u('2025-12-15T15:00:00Z')), ev('early', u('2025-12-15T09:00:00Z')),
    ev('allday', u('2025-12-15T00:00:00Z'), true, u('2025-12-16T00:00:00Z')),
    ev('tmrw', u('2025-12-16T10:00:00Z')), ev('later', u('2025-12-19T10:00:00Z')),
    ev('past', u('2025-12-14T10:00:00Z')), ev('far', u('2026-01-30T10:00:00Z')),
  ], 0, now);
  assert.deepEqual(g.map((x) => [x.day, x.label]), [['2025-12-15', 'Today'], ['2025-12-16', 'Tomorrow'], ['2025-12-19', 'Fri 19 Dec']]);
  assert.deepEqual(g[0].items.map((i) => i.id), ['allday', 'early', 'late']);
});
test('a fixed tzo moves late events to the next local day', () => {
  const now = u('2025-12-15T08:00:00Z');
  const g = groupByDay([ev('night', u('2025-12-15T23:30:00Z'))], -60, now); // Berlin winter
  assert.deepEqual(g.map((x) => [x.day, x.label]), [['2025-12-16', 'Tomorrow']]);
});
test('multi-day all-day event appears on each day', () => {
  const g = groupByDay([ev('trip', u('2025-12-16T00:00:00Z'), true, u('2025-12-18T00:00:00Z'))], 0, u('2025-12-15T08:00:00Z'));
  assert.deepEqual(g.map((x) => x.day), ['2025-12-16', '2025-12-17']);
});
test('DST: per-timestamp offsets (Europe/Berlin, 2025-10-26)', () => {
  const change = u('2025-10-26T01:00:00Z');
  const tzoAt = (t: number) => (t < change ? -120 : -60);
  const now = u('2025-10-25T20:00:00Z'); // 22:00 local, still the 25th
  const g = groupByDay([
    ev('sat-late', u('2025-10-25T21:30:00Z')), // 23:30 CEST = still 25th
    ev('sun-early', u('2025-10-25T22:30:00Z')), // 00:30 CEST = 26th
    ev('sun-after', u('2025-10-26T23:30:00Z')), // 00:30 CET on the 27th
  ], -120, now, 14, tzoAt);
  assert.deepEqual(g.map((x) => [x.day, x.items.map((i) => i.id)]), [
    ['2025-10-25', ['sat-late']], ['2025-10-26', ['sun-early']], ['2025-10-27', ['sun-after']]]);
  // the same instant with a flat -120 lands on the wrong day
  const flat = groupByDay([ev('x', u('2025-10-26T22:30:00Z'))], -120, now, 14);
  const dst = groupByDay([ev('x', u('2025-10-26T22:30:00Z'))], -120, now, 14, tzoAt);
  assert.equal(flat[0].day, '2025-10-27'); // 00:30 CEST
  assert.equal(dst[0].day, '2025-10-26'); // 23:30 CET
});
test('fromHome gives stable synthetic ids', () => {
  const r = fromHome([{ start: 10, end: 20, all_day: false, title: 'a', where: 'Zoom' }, { start: 10, end: 20, all_day: true, title: 'b' }]);
  assert.deepEqual(r.map((x) => x.id), ['home-10-0', 'home-10-1']);
  assert.equal(r[0].where, 'Zoom');
  assert.equal('where' in r[1], false);
  assert.equal(new Set(r.map((x) => x.id)).size, 2);
});
