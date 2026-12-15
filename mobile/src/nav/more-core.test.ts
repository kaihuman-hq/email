import { test } from 'node:test';
import assert from 'node:assert/strict';
import { MORE_ROWS, failedSends, moreRows, rowLabel, setFailedSends } from './more-core.ts';

test('ten rows in the r2 order, Sent after Outbox', () => {
  assert.deepEqual(MORE_ROWS.map((r) => r.label),
    ['Activity', 'Projects', 'Labels', 'Rules', 'Sent', 'Outbox & drafts', 'Calendar', 'Spam', 'Trash', 'Settings']);
  assert.equal(new Set(MORE_ROWS.map((r) => r.key)).size, 10);
  assert.equal(MORE_ROWS.find((r) => r.key === 'sent')!.route, '/list?view=sent');
  for (const r of MORE_ROWS) assert.ok(r.route.startsWith('/') && r.icon, r.key);
});
test('all rows are ready', () => {
  assert.equal(MORE_ROWS.filter((r) => r.ready).length, 10);
  assert.equal(MORE_ROWS.find((r) => r.key === 'settings')!.route, '/settings');
});
test('accessibility label reads the badge and readiness', () => {
  const outbox = MORE_ROWS.find((r) => r.key === 'outbox')!;
  assert.equal(rowLabel({ ...outbox, ready: true, badge: 2 }), 'Outbox & drafts, 2 failed');
  assert.equal(rowLabel({ ...outbox, ready: true, badge: 0 }), 'Outbox & drafts');
  assert.equal(rowLabel({ ...outbox, ready: false }), 'Outbox & drafts, coming soon');
  assert.equal(rowLabel(MORE_ROWS.find((r) => r.key === 'settings')!), 'Settings');
});
test('moreRows lists all ten', () => {
  assert.equal(moreRows().length, 10);
  assert.equal(moreRows({}).length, 10);
});
test('failed sends put a badge on the outbox row only', () => {
  const o = (rows: readonly { key: string; badge?: number }[]) => rows.find((r) => r.key === 'outbox')!.badge;
  assert.equal(o(moreRows()), undefined);
  assert.equal(o(moreRows(undefined, 2)), 2);
  assert.equal(moreRows(undefined, 2).filter((r) => r.badge).length, 1);
  setFailedSends(3);
  assert.equal(failedSends(), 3);
  assert.equal(o(moreRows()), 3);
  setFailedSends(0);
  assert.equal(o(moreRows({})), undefined);
});
