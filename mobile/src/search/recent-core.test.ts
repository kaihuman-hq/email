import { test } from 'node:test';
import assert from 'node:assert/strict';
import { add } from './recent-core.ts';

test('newest first, dedup ignores case, blank ignored', () => {
  assert.deepEqual(add(['a', 'B'], 'b'), ['b', 'a']);
  assert.deepEqual(add(['a'], '  '), ['a']);
  assert.deepEqual(add(['a'], ' x '), ['x', 'a']);
});
test('cap 8', () => {
  let l: string[] = [];
  for (let i = 0; i < 12; i++) l = add(l, `q${i}`);
  assert.equal(l.length, 8);
  assert.equal(l[0], 'q11');
});
