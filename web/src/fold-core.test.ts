import { test } from 'node:test';
import assert from 'node:assert/strict';
import { foldFlags, stepCursor } from './fold-core.ts';

const read = (n: number) => Array.from({ length: n }, () => ({ unread: false }));

test('under 4 messages nothing folds', () => {
  for (const n of [0, 1, 2, 3]) assert.deepEqual(foldFlags(read(n)).filter(Boolean), []);
});

test('read messages fold except the last', () => {
  const f = foldFlags(read(12));
  assert.equal(f.filter(Boolean).length, 11);
  assert.equal(f[11], false);
});

test('unread and last never fold', () => {
  const m = read(6);
  m[2]!.unread = true;
  m[5]!.unread = true;
  assert.deepEqual(foldFlags(m), [true, true, false, true, true, false]);
});

test('the cursor starts at the last message and stays in range', () => {
  assert.equal(stepCursor(-1, 5, -1), 3);
  assert.equal(stepCursor(-1, 5, 1), 4);
  assert.equal(stepCursor(4, 5, 1), 4);
  assert.equal(stepCursor(0, 5, -1), 0);
  assert.equal(stepCursor(2, 5, 1), 3);
  assert.equal(stepCursor(0, 0, 1), -1);
});
