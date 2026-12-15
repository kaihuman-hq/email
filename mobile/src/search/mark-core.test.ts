import { test } from 'node:test';
import assert from 'node:assert/strict';
import { parseMarks } from './mark-core.ts';

test('splits marks and unescapes', () => {
  assert.deepEqual(parseMarks('a &amp; <mark>b</mark> c'), [
    { text: 'a & ', mark: false }, { text: 'b', mark: true }, { text: ' c', mark: false },
  ]);
});
test('ignores other tags, entities decoded once', () => {
  assert.deepEqual(parseMarks('<b>x</b>&amp;lt; &quot;<mark>y</mark>'), [
    { text: 'x&lt; "', mark: false }, { text: 'y', mark: true },
  ]);
});
test('plain text and empty', () => {
  assert.deepEqual(parseMarks(''), []);
  assert.deepEqual(parseMarks('it&#39;s'), [{ text: "it's", mark: false }]);
});
