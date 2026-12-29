import { test } from 'node:test';
import assert from 'node:assert/strict';
import { Gate, targets } from './view-prefetch-core.ts';

test('the current view is not fetched', () => {
  assert.deepEqual(targets('/containers/needs-answer', -60), ['/overview', '/today?tzo=-60', '/containers/feed', '/containers/waiting', '/zen', '/categories']);
  assert.deepEqual(targets('/today?tzo=-60', -60), ['/overview', '/containers/feed', '/containers/waiting', '/containers/needs-answer', '/zen', '/categories']);
  assert.deepEqual(targets('/containers/feed?f=unread', 0), ['/overview', '/today?tzo=0', '/containers/waiting', '/containers/needs-answer', '/zen', '/categories']);
  assert.equal(targets('/containers/done', 120).length, 7);
});

test('gate: once per window', () => {
  const g = new Gate(10_000);
  assert.equal(g.ok(0), true);
  assert.equal(g.ok(9_999), false);
  assert.equal(g.ok(10_000), true);
  assert.equal(g.ok(10_001), false);
});

// fix WP-1: a change while the gate is shut is not lost: one run when it opens.
import { Gate as G2 } from './view-prefetch-core.ts';
test('Gate.wait: ms until the next run is allowed', () => {
  const g = new G2(10_000);
  assert.equal(g.wait(0), 0);
  assert.equal(g.ok(1000), true);
  assert.equal(g.wait(4000), 7000);
  assert.equal(g.wait(11_000), 0);
});
