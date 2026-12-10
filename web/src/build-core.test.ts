import { test } from 'node:test';
import assert from 'node:assert/strict';
import { autoReload, stale } from './build-core.ts';

test('stale only when both ids are known and differ', () => {
  assert.equal(stale('a1', 'b2'), true);
  assert.equal(stale('a1', 'a1'), false);
  assert.equal(stale('', 'b2'), false);
  assert.equal(stale('a1', null), false);
  assert.equal(stale(null, undefined), false);
});

test('auto reload only when hidden and not composing', () => {
  assert.equal(autoReload(true, false), true);
  assert.equal(autoReload(true, true), false);
  assert.equal(autoReload(false, false), false);
});
