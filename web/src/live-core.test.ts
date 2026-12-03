import { test } from 'node:test';
import assert from 'node:assert/strict';
import { ago, backoff, needsManualReconnect } from './live-core.ts';

test('backoff doubles and caps at 30 s', () => {
  assert.deepEqual([0, 1, 2, 3, 4, 5, 6, 40].map(backoff), [1000, 2000, 4000, 8000, 16000, 30000, 30000, 30000]);
});

test('a CLOSED EventSource is reconnected by hand, CONNECTING is left to the browser', () => {
  assert.equal(needsManualReconnect(2), true);
  assert.equal(needsManualReconnect(0), false);
  assert.equal(needsManualReconnect(1), false);
});

test('ago', () => {
  assert.equal(ago(undefined, 1000), 'never');
  assert.equal(ago(1000, 6000), '5 s ago');
  assert.equal(ago(0 + 1, 1 + 300_000), '5 min ago');
  assert.equal(ago(1, 1 + 7_200_000), '2 h ago');
});
