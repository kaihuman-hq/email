import test from 'node:test';
import assert from 'node:assert/strict';
import { railOpen, railLabel, todayCount } from './rail-core.ts';

test('rail defaults to collapsed; only "1" opens it', () => {
  assert.equal(railOpen(null), false);
  assert.equal(railOpen('0'), false);
  assert.equal(railOpen('true'), false);
  assert.equal(railOpen('1'), true);
});

test('button label names the action', () => {
  assert.equal(railLabel(false), 'Show next 7 days');
  assert.equal(railLabel(true), 'Hide next 7 days');
});

test('todayCount counts events of the today section only', () => {
  const days = [{ day: '2026-12-10', n: 3 }, { day: '2026-12-11', n: 2 }];
  assert.equal(todayCount(days, '2026-12-10'), 3);
  assert.equal(todayCount(days, '2026-12-12'), 0);
  assert.equal(todayCount([], null), 0);
});
