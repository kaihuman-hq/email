import { test } from 'node:test';
import assert from 'node:assert/strict';
import { presets, parseWhen, formatFuture, localDay } from './when-core.ts';

// Local clocks; 2026-12-09 is a Wednesday.
const wed = (h: number, m = 0) => new Date(2026, 11, 9, h, m);
const ids = (now: Date) => presets(now).map((p) => p.id);
const atOf = (now: Date, id: string) => presets(now).find((p) => p.id === id)!.at;

test('Wednesday 10:20: all four, later today rounded up to 14:00', () => {
  const now = wed(10, 20);
  assert.deepEqual(ids(now), ['later', 'tomorrow', 'weekend', 'next-week']);
  assert.deepEqual(atOf(now, 'later'), new Date(2026, 11, 9, 14, 0));
  assert.deepEqual(atOf(now, 'tomorrow'), new Date(2026, 11, 10, 8, 0));
  assert.deepEqual(atOf(now, 'weekend'), new Date(2026, 11, 12, 9, 0));
  assert.deepEqual(atOf(now, 'next-week'), new Date(2026, 11, 14, 8, 0));
});

test('on the hour stays on the hour', () => {
  assert.deepEqual(atOf(wed(9), 'later'), new Date(2026, 11, 9, 12, 0));
});

test('evening: no later today', () => {
  assert.deepEqual(ids(wed(19, 30)), ['tomorrow', 'weekend', 'next-week']);
});

test('Saturday: no weekend; Sunday: no weekend and no next week (Monday is tomorrow)', () => {
  const sat = new Date(2026, 11, 12, 10);
  assert.deepEqual(ids(sat), ['later', 'tomorrow', 'next-week']);
  assert.deepEqual(atOf(sat, 'next-week'), new Date(2026, 11, 14, 8));
  const sun = new Date(2026, 11, 13, 20);
  assert.deepEqual(ids(sun), ['tomorrow']);
  assert.deepEqual(atOf(sun, 'tomorrow'), new Date(2026, 11, 14, 8));
});

test('Monday: next week is in seven days', () => {
  const mon = new Date(2026, 11, 14, 9);
  assert.deepEqual(atOf(mon, 'next-week'), new Date(2026, 11, 21, 8));
  assert.deepEqual(atOf(mon, 'weekend'), new Date(2026, 11, 19, 9));
});

test('typed forms', () => {
  const now = wed(10);
  assert.deepEqual(parseWhen('3h', now), new Date(2026, 11, 9, 13));
  assert.deepEqual(parseWhen('fri 9:30pm', now), new Date(2026, 11, 11, 21, 30));
  assert.deepEqual(parseWhen('wed', now), new Date(2026, 11, 16, 8));
  assert.deepEqual(parseWhen('2026-12-24', now), new Date(2026, 11, 24, 8));
  assert.equal(parseWhen('2026-02-31', now), null);
  assert.equal(parseWhen('2020-01-01', now), null);
  assert.equal(parseWhen('soon', now), null);
});

test('formatting', () => {
  const now = wed(10);
  assert.equal(formatFuture(new Date(2026, 11, 9, 14), now), 'Today 2:00 PM');
  assert.equal(formatFuture(new Date(2026, 11, 10, 8), now), 'Tomorrow 8:00 AM');
  assert.equal(formatFuture(new Date(2026, 11, 12, 9), now), 'Sat 9:00 AM');
  assert.equal(formatFuture(new Date(2026, 11, 24, 8), now), 'Dec 24, 8:00 AM');
  assert.equal(localDay(new Date(2026, 0, 5, 23)), '2026-01-05');
});
