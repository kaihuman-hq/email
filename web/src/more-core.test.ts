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
