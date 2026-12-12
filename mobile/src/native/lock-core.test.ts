import { test } from 'node:test';
import assert from 'node:assert/strict';
import { GRACE_MS, initial, onBackground, onForeground, pendingRoute, unlocked } from './lock-core.ts';

test('cold start locked only when enabled', () => {
  assert.equal(initial(true).locked, true);
  assert.equal(initial(false).locked, false);
});
test('short absence stays unlocked, long locks', () => {
  let s = unlocked(initial(true));
  s = onForeground(onBackground(s, 1000), 1000 + GRACE_MS - 1);
  assert.equal(s.locked, false);
  s = onForeground(onBackground(s, 5000), 5000 + GRACE_MS);
  assert.equal(s.locked, true);
});
test('disabled never locks', () => {
  const s = onForeground(onBackground(initial(false), 0), 10 ** 9);
  assert.equal(s.locked, false);
});
test('background while locked keeps lock', () => {
  const s = onForeground(onBackground(initial(true), 0), 1);
  assert.equal(s.locked, true);
});
test('notification route waits behind lock', () => {
  assert.deepEqual(pendingRoute(initial(true), '/thread/1'), { now: null, later: '/thread/1' });
  assert.deepEqual(pendingRoute(unlocked(initial(true)), '/thread/1'), { now: '/thread/1', later: null });
});
