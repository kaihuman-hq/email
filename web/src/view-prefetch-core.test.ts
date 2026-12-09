import { test } from 'node:test';
import assert from 'node:assert/strict';
import { Gate, targets } from './view-prefetch-core.ts';

test('the current view is not fetched', () => {
  assert.deepEqual(targets('/containers/needs-answer', -60), ['/overview', '/today?tzo=-60', '/containers/feed']);
  assert.deepEqual(targets('/today?tzo=-60', -60), ['/overview', '/containers/feed', '/containers/needs-answer']);
  assert.deepEqual(targets('/containers/feed?f=unread', 0), ['/overview', '/today?tzo=0', '/containers/needs-answer']);
  assert.equal(targets('/containers/done', 120).length, 4);
});

test('gate: once per window', () => {
  const g = new Gate(10_000);
  assert.equal(g.ok(0), true);
  assert.equal(g.ok(9_999), false);
  assert.equal(g.ok(10_000), true);
  assert.equal(g.ok(10_001), false);
});
