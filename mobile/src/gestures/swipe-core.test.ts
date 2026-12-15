import { test } from 'node:test';
import assert from 'node:assert/strict';
import { decide, axisLock, progress, resist, armed, tickDue, tilt, COMMIT, DELETE_AT, deepProgress } from './swipe-core.ts';

const W = 390;

test('commit at 35% of the width, either side', () => {
  assert.equal(decide({ dx: W * COMMIT, vx: 0, width: W }), 'right');
  assert.equal(decide({ dx: -W * COMMIT, vx: 0, width: W }), 'left');
  assert.equal(decide({ dx: W * COMMIT - 1, vx: 0, width: W }), 'cancel');
});

test('a flick commits early, a flick back cancels', () => {
  assert.equal(decide({ dx: 40, vx: 0.8, width: W }), 'right');
  assert.equal(decide({ dx: -40, vx: -0.8, width: W }), 'left');
  assert.equal(decide({ dx: 20, vx: 2, width: W }), 'cancel');
  assert.equal(decide({ dx: W * 0.6, vx: -0.9, width: W }), 'cancel');
});

test('vertical first scrolls', () => {
  assert.equal(axisLock(3, 4), null);
  assert.equal(axisLock(5, 12), 'y');
  assert.equal(decide({ dx: 200, vx: 1, width: W, axis: 'y' }), 'scroll');
});

test('progress, resistance and arming', () => {
  assert.equal(progress(W * COMMIT / 2, W), 0.5);
  assert.equal(progress(W, W), 1);
  assert.equal(resist(50, W), 50);
  const r = resist(W * 2, W);
  assert.ok(r > W * COMMIT && r < W);
  assert.ok(resist(W * 3, W) > r);
  assert.equal(armed(W * 0.4, W), 1);
  assert.equal(armed(-W * 0.4, W), -1);
  assert.equal(armed(10, W), 0);
});

test('one haptic tick per side change', () => {
  assert.equal(tickDue(0, 1), true);
  assert.equal(tickDue(1, 1), false);
  assert.equal(tickDue(1, 0), false);
  assert.equal(tickDue(0, -1), true);
  assert.equal(tickDue(1, -1), true);
});

test('deck tilt is bounded', () => {
  assert.equal(tilt(0, W), 0);
  assert.equal(tilt(W * 5, W), 9);
  assert.equal(tilt(-W * 5, W), -9);
});

test('deep left drag deletes, a flick alone never does', () => {
  assert.equal(DELETE_AT, 0.7);
  assert.equal(decide({ dx: -W * DELETE_AT, vx: 0, width: W, deep: true }), 'delete');
  assert.equal(decide({ dx: -W * DELETE_AT, vx: 0, width: W }), 'left');
  assert.equal(decide({ dx: -W * 0.5, vx: 0, width: W, deep: true }), 'left');
  assert.equal(decide({ dx: -W * 0.5, vx: -2, width: W, deep: true }), 'left');
  assert.equal(decide({ dx: -60, vx: -3, width: W, deep: true }), 'left');
  assert.equal(decide({ dx: -W * 0.8, vx: 0.9, width: W, deep: true }), 'cancel');
  assert.equal(decide({ dx: W * 0.8, vx: 0, width: W, deep: true }), 'right');
});

test('armed tier -2 and its tick', () => {
  assert.equal(armed(-W * 0.7, W, true), -2);
  assert.equal(armed(-W * 0.7, W), -1);
  assert.equal(armed(-W * 0.5, W, true), -1);
  assert.equal(armed(W * 0.9, W, true), 1);
  assert.equal(tickDue(-1, -2), true);
  assert.equal(tickDue(-2, -1), true);
  assert.equal(tickDue(-2, -2), false);
});

test('deepProgress runs from commit to delete on the left', () => {
  assert.equal(deepProgress(-W * COMMIT, W), 0);
  assert.equal(deepProgress(-W * DELETE_AT, W), 1);
  assert.equal(deepProgress(-W, W), 1);
  assert.equal(deepProgress(W * 0.6, W), 0);
  assert.ok(Math.abs(deepProgress(-W * 0.525, W) - 0.5) < 1e-9);
});
