import { test } from 'node:test';
import assert from 'node:assert/strict';
import { afterRemoval, restoredCursor } from './cursor-core.ts';

const order = ['a', 'stack:s', 'b', 'c', 'd'];

test('next visible row in document order', () => {
  assert.equal(afterRemoval(order, 'b', new Set(['b'])), 'c');
});
test('several gone at once: skips them all', () => {
  assert.equal(afterRemoval(order, 'b', new Set(['b', 'c'])), 'd');
});
test('last row gone: the previous one', () => {
  assert.equal(afterRemoval(order, 'd', new Set(['d', 'c'])), 'b');
});
test('everything gone: none', () => {
  assert.equal(afterRemoval(['a'], 'a', new Set(['a'])), null);
});
test('across stack borders: a removed stack head with its members goes to the row after them', () => {
  assert.equal(afterRemoval(order, 'stack:s', new Set(['stack:s', 'b', 'c'])), 'd');
  assert.equal(afterRemoval(['stack:s', 'b', 'x'], 'b', new Set(['b'])), 'x');
});
test('cursor not removed: stays', () => {
  assert.equal(afterRemoval(order, 'a', new Set(['c'])), 'a');
});
test('no cursor (fresh list): first remaining row', () => {
  assert.equal(afterRemoval(order, null, new Set(['a'])), 'stack:s');
  assert.equal(afterRemoval(order, 'zz', new Set()), 'a');
});
test('undo: the restored row wins when present, else the current cursor', () => {
  assert.equal(restoredCursor(['a', 'b', 'c'], 'b', 'c'), 'b');
  assert.equal(restoredCursor(['a', 'c'], 'b', 'c'), 'c');
  assert.equal(restoredCursor(['a', 'c'], '', 'c'), 'c');
});
