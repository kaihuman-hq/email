import { test } from 'node:test';
import assert from 'node:assert/strict';
import { MORE_ROWS, moreRows, rowLabel } from './more-core.ts';

test('nine rows in the r2 order', () => {
  assert.deepEqual(MORE_ROWS.map((r) => r.label),
    ['Activity', 'Projects', 'Labels', 'Rules', 'Outbox & drafts', 'Calendar', 'Spam', 'Trash', 'Settings']);
  assert.equal(new Set(MORE_ROWS.map((r) => r.key)).size, 9);
  for (const r of MORE_ROWS) assert.ok(r.route.startsWith('/') && r.icon, r.key);
});
test('only Settings is ready in WP-0', () => {
  assert.deepEqual(MORE_ROWS.filter((r) => r.ready).map((r) => r.key), ['settings']);
  assert.equal(MORE_ROWS.find((r) => r.key === 'settings')!.route, '/settings');
});
test('accessibility label reads the badge and readiness', () => {
  const outbox = MORE_ROWS.find((r) => r.key === 'outbox')!;
  assert.equal(rowLabel({ ...outbox, ready: true, badge: 2 }), 'Outbox & drafts, 2 failed');
  assert.equal(rowLabel({ ...outbox, ready: true, badge: 0 }), 'Outbox & drafts');
  assert.equal(rowLabel(outbox), 'Outbox & drafts, coming soon');
  assert.equal(rowLabel(MORE_ROWS.find((r) => r.key === 'settings')!), 'Settings');
});
test('moreRows lists all nine', () => {
  assert.equal(moreRows().length, 9);
  assert.equal(moreRows({}).length, 9);
});
