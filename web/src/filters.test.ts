import { test } from 'node:test';
import assert from 'node:assert/strict';

(globalThis as { location?: unknown }).location = { origin: 'http://x' };
const { fromHash, toHash } = await import('./filters.ts');

test('set-aside, snoozed and dev views round-trip through the hash', () => {
  for (const [url, hash] of [['/view/set-aside', '#set-aside'], ['/view/snoozed', '#snoozed'], ['/dev', '#dev'], ['/categories', '#categories'], ['/view/todos', '#todos']]) {
    assert.equal(toHash(url), hash);
    assert.equal(fromHash(hash), url);
  }
});

test('containers and unknown hashes', () => {
  assert.equal(fromHash('#feed?f=unread'), '/containers/feed?f=unread');
  assert.equal(fromHash('#nope'), null);
});
