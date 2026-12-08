import test from 'node:test';
import assert from 'node:assert/strict';
import { frameHeight } from './frame-core.ts';

test('measured height wins, rounded up', () => assert.equal(frameHeight(412.2, 140), 413));
test('falls back to the estimate', () => {
  assert.equal(frameHeight(null, 140), 140);
  assert.equal(frameHeight(0, 140), 140);
  assert.equal(frameHeight(NaN, 140), 140);
});
test('capped', () => assert.equal(frameHeight(1e6, 1), 30000));
