import { test } from 'node:test';
import assert from 'node:assert/strict';
import { checkSweep, checkSuggestNow, zeroChecker } from './check-zero-core.ts';
import { checkerFor } from './check-core.ts';

test('sweep checker flags bad shapes', () => {
  assert.deepEqual(checkSweep({ batches: [], setup: { notice_rules: true, feed_expire: false }, total: 0, est_seconds: 0 }), []);
  const p = checkSweep({ batches: [{ id: 'x', source: 'nope', ids: [], suggest: { action: 'move' } }], setup: {}, total: 'a' });
  assert.ok(p.some((x) => x.includes('source')));
  assert.ok(p.some((x) => x.includes('move needs to')));
  assert.ok(p.some((x) => x.includes('ids')));
  assert.ok(p.some((x) => x.includes('setup')));
  assert.ok(p.some((x) => x.includes('total')));
});

test('suggest checker and routing', () => {
  assert.deepEqual(checkSuggestNow({ key: 'from:a', text: 't', actions: [{ id: 'delete' }] }), []);
  assert.ok(checkSuggestNow({ key: 'k', text: 't', actions: [{ id: 'zap' }] }).length);
  assert.ok(zeroChecker('sweep.json'));
  assert.equal(zeroChecker('home.json'), null);
  assert.equal(checkerFor('sweep.json'), checkSweep);
});

test('a batch without avatar is fine', async () => {
  const { checkBatch } = await import('./check-zero-core.ts');
  assert.deepEqual(checkBatch({ id: 'rest', source: 'rest', title: 'Rest', count: 1, unread: 0, why: 'x', ids: ['1'], sample: [], suggest: { action: 'done' }, alts: [] }), []);
});
