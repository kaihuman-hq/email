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

test('settings opens from #settings', () => {
  assert.equal(fromHash('#settings'), '/settings');
  assert.equal(toHash('/settings'), '#settings');
});

test('containers and unknown hashes', () => {
  assert.equal(fromHash('#feed?f=unread'), '/containers/feed?f=unread');
  assert.equal(fromHash('#nope'), null);
});

test('calendar view and date ride in the hash', () => {
  assert.equal(fromHash('#calendar?v=week&d=2026-12-15'), '/calendar?v=week&d=2026-12-15');
  assert.equal(toHash('/calendar?v=week&d=2026-12-15'), '#calendar?v=week&d=2026-12-15');
  assert.equal(fromHash('#calendar'), '/calendar');
  assert.equal(toHash('/calendar'), '#calendar');
});

test('#today opens the Today view and back', () => {
  assert.equal(fromHash('#today'), '/today');
  assert.equal(toHash('/today'), '#today');
});
