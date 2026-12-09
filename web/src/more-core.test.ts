import { test } from 'node:test';
import assert from 'node:assert/strict';
import { nextOffset, offsetOf, withLimit, withOffset } from './more-core.ts';

test('withLimit adds limit once', () => {
  assert.equal(withLimit('/containers/done', 200), '/containers/done?limit=200');
});
test('withLimit replaces an existing limit (C1: limit=200&limit=300 was a 400)', () => {
  assert.equal(withLimit('/containers/done?limit=200', 300), '/containers/done?limit=300');
  assert.equal(withLimit('/search?q=a&limit=200&f=x', 300), '/search?q=a&f=x&limit=300');
});
test('withLimit keeps other parameters and fragments of the path', () => {
  assert.equal(withLimit('/view/label?name=a%20b', 150), '/view/label?name=a%20b&limit=150');
});
test('nextOffset subtracts own removals, never below 0', () => {
  assert.equal(nextOffset(200, 0), 200);
  assert.equal(nextOffset(200, 3), 197);
  assert.equal(nextOffset(2, 5), 0);
});
test('offsetOf reads offset from a path', () => {
  assert.equal(offsetOf('/containers/done?offset=200'), 200);
  assert.equal(offsetOf('/search?q=x&offset=100&f=a'), 100);
  assert.equal(offsetOf('/containers/done'), null);
});
test('withOffset rewrites the offset only', () => {
  assert.equal(withOffset('/containers/done?offset=200&f=x', 197), '/containers/done?offset=197&f=x');
});
test('withLimit 0 drops limit', () => {
  assert.equal(withLimit('/containers/done?limit=200', 0), '/containers/done');
  assert.equal(withLimit('/search?q=a&limit=200', 0), '/search?q=a');
});

// fix WP-1: keyset tails (`after=<at>.<id>&n=<loaded>`), dedupe for offset tails.
import { isTail, loadedBy, keyset, freshRows } from './more-core.ts';
test('isTail: offset or after tails, not refreshes', () => {
  assert.equal(isTail('/containers/done?after=17.5&n=100'), true);
  assert.equal(isTail('/search?q=a&offset=100'), true);
  assert.equal(isTail('/containers/done?limit=200'), false);
  assert.equal(isTail('/containers/done'), false);
});
test('keyset: only after tails skip the removal correction', () => {
  assert.equal(keyset('/containers/done?after=17.5&n=100'), true);
  assert.equal(keyset('/zen?c=feed&after=1.2&n=60'), true);
  assert.equal(keyset('/search?q=a&offset=100'), false);
});
test('loadedBy: rows loaded once the tail page lands', () => {
  assert.equal(loadedBy('/containers/done?after=17.5&n=200', 100), 300);
  assert.equal(loadedBy('/search?q=a&offset=100', 100), 200);
  assert.equal(loadedBy('/containers/done', 100), null);
});
test('freshRows drops rows already on screen or removed since the refresh (offset tails repeat nothing)', () => {
  const seen = new Set(['3', '4']);
  assert.deepEqual(freshRows(['5', '4', '3', '2'], seen), [true, false, false, true]);
  // A row twice in one answer is kept once.
  assert.deepEqual(freshRows(['2', '2'], new Set()), [true, false]);
});
// fix2 search: snapshot tails (`snap=<key>&n=<position>`) never shift, like keyset tails.
test('search snapshot tails are keyset-like tails', () => {
  const p = '/search?q=walrus&snap=0a1b&n=100';
  assert.equal(isTail(p), true);
  assert.equal(keyset(p), true, 'no offset step-back, no dedup');
  assert.equal(loadedBy(p, 100), 200);
  assert.equal(keyset('/search?q=snap%3Dx&offset=100'), false, 'escaped q text is not a tail mark');
});
