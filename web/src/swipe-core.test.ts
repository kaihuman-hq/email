import { test } from 'node:test';
import assert from 'node:assert/strict';
import { axisLock, decide, eligible, FLICK_MIN_PX, LOCK_PX } from './swipe-core.ts';

const W = 390;

test('axis: nothing is decided before the finger moved the lock distance', () => {
  assert.equal(axisLock(3, 2), null);
  assert.equal(axisLock(LOCK_PX - 1, 0), null);
});

test('axis: vertical movement first means scroll; horizontal first means swipe', () => {
  assert.equal(axisLock(4, 12), 'y');
  assert.equal(axisLock(10, 10), 'y'); // a tie scrolls: scrolling is the common gesture
  assert.equal(axisLock(14, 4), 'x');
  assert.equal(axisLock(-14, 4), 'x');
});

test('past 35% of the row width: right = done, left = snooze', () => {
  assert.equal(decide({ dx: 0.36 * W, dy: 4, dt: 900, width: W }), 'done');
  assert.equal(decide({ dx: -0.36 * W, dy: 4, dt: 900, width: W }), 'snooze');
});

test('a fast flick counts even when it is short', () => {
  assert.equal(decide({ dx: 60, dy: 2, dt: 80, width: W }), 'done');
  assert.equal(decide({ dx: -60, dy: 2, dt: 80, width: W }), 'snooze');
  // Fast but tiny: not a flick.
  assert.equal(decide({ dx: FLICK_MIN_PX - 1, dy: 0, dt: 10, width: W }), 'cancel');
});

test('below the threshold and slow: cancel (the row springs back)', () => {
  assert.equal(decide({ dx: 0.3 * W, dy: 0, dt: 900, width: W }), 'cancel');
  assert.equal(decide({ dx: -40, dy: 0, dt: 600, width: W }), 'cancel');
  assert.equal(decide({ dx: 0, dy: 0, dt: 100, width: W }), 'cancel');
});

test('a gesture that went vertical first is a scroll, whatever the release', () => {
  assert.equal(decide({ dx: 200, dy: 20, dt: 200, width: W, axis: 'y' }), 'scroll');
  assert.equal(decide({ dx: 20, dy: 200, dt: 200, width: W }), 'scroll');
});

test('no zero-width row decides anything by distance', () => {
  assert.equal(decide({ dx: 5, dy: 0, dt: 900, width: 0 }), 'cancel');
});

test('eligible: ordinary rows only, not Screener rows or stack heads', () => {
  assert.equal(eligible({ thrid: '12' }), true);
  assert.equal(eligible({ thrid: '12', screener: true }), false);
  assert.equal(eligible({ thrid: '12', stackHead: true }), false);
  assert.equal(eligible({ thrid: '' }), false);
  assert.equal(eligible({ thrid: '12', picking: true }), false);
});
