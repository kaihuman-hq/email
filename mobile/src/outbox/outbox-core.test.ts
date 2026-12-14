import { test } from 'node:test';
import assert from 'node:assert/strict';
import { badge, sections, toLine } from './outbox-core.ts';

const f = { id: '1', to: ['a@x.example'], subject: 's', error: 'e', at: 1 };
const s = { id: '2', to: ['b@x.example'], subject: 's', send_at: 2 };
const u = { id: '3', subject: 's' };

test('sections: failed first, empty ones dropped', () => {
  assert.deepEqual(sections({ scheduled: [s], failed: [f], unfiled: [u] }).map((x) => x.key), ['failed', 'scheduled', 'unfiled']);
  assert.deepEqual(sections({ scheduled: [s], failed: [], unfiled: [] }).map((x) => x.key), ['scheduled']);
  assert.deepEqual(sections({ scheduled: [], failed: [], unfiled: [] }), []);
});
test('badge counts failed only', () => {
  assert.equal(badge(undefined), 0);
  assert.equal(badge({ scheduled: [s], failed: [f, f], unfiled: [u] }), 2);
});
test('toLine', () => {
  assert.equal(toLine(['ana@x.example']), 'ana');
  assert.equal(toLine(['Ana Costa <ana@x.example>', 'ben@x.example']), 'Ana, ben');
  assert.equal(toLine(['a@x', 'b@x', 'c@x', 'd@x']), 'a, b +2');
  assert.equal(toLine([]), 'No recipients');
});
