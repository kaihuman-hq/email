import { test } from 'node:test';
import assert from 'node:assert/strict';
import { MORE_ROWS, failedSends, moreRows, rowLabel, setFailedSends } from './more-core.ts';

test('eleven rows in the r2 order, Sweep first, Sent after Outbox', () => {
  assert.deepEqual(MORE_ROWS.map((r) => r.label),
    ['Sweep', 'Activity', 'Projects', 'Labels', 'Rules', 'Sent', 'Outbox & drafts', 'Calendar', 'Spam', 'Trash', 'Settings']);
  assert.equal(new Set(MORE_ROWS.map((r) => r.key)).size, 11);
  assert.equal(MORE_ROWS.find((r) => r.key === 'sent')!.route, '/list?view=sent');
  for (const r of MORE_ROWS) assert.ok(r.route.startsWith('/') && r.icon, r.key);
});
test('all rows are ready', () => {
  assert.equal(MORE_ROWS.filter((r) => r.ready).length, 11);
  assert.equal(MORE_ROWS.find((r) => r.key === 'settings')!.route, '/settings');
});
test('accessibility label reads the badge and readiness', () => {
  const outbox = MORE_ROWS.find((r) => r.key === 'outbox')!;
  assert.equal(rowLabel({ ...outbox, ready: true, badge: 2 }), 'Outbox & drafts, 2 failed');
  assert.equal(rowLabel({ ...outbox, ready: true, badge: 0 }), 'Outbox & drafts');
  assert.equal(rowLabel({ ...outbox, ready: false }), 'Outbox & drafts, coming soon');
  assert.equal(rowLabel(MORE_ROWS.find((r) => r.key === 'settings')!), 'Settings');
});
test('moreRows lists all eleven', () => {
  assert.equal(moreRows().length, 11);
  assert.equal(moreRows({}).length, 11);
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

import { DRAWER_GROUPS, drawerGroups, drawerWidth, tileFigure, tileLabel, viewTiles } from './more-core.ts';

test('drawer groups hold every More row but Settings, once', () => {
  const keys = DRAWER_GROUPS.flatMap((g) => g.keys);
  assert.equal(new Set(keys).size, keys.length);
  assert.deepEqual([...keys, 'settings'].sort(), MORE_ROWS.map((r) => r.key).sort());
  const g = drawerGroups(moreRows(undefined, 2));
  assert.deepEqual(g.map((x) => x.title), ['Organize', 'Review', 'Clean up']);
  assert.equal(g[1].rows.find((r) => r.key === 'outbox')!.badge, 2);
  assert.equal(g[1].rows[0].key, 'sweep');
});
test('view tiles: screener route, counts, two big', () => {
  const t = viewTiles({ screener: { total: 4, unread: 0 }, 'needs-answer': { total: 10, unread: 3 }, feed: { total: 120, unread: 0 } });
  assert.equal(t[0].route, '/screener');
  assert.equal(t.find((x) => x.view === 'feed')!.route, '/list?view=feed');
  assert.deepEqual(t.filter((x) => x.big).map((x) => x.view), ['screener', 'needs-answer']);
  assert.equal(tileLabel(t[0]), 'Screener, 4 waiting');
  assert.equal(tileLabel(t[1]), 'Needs answer, 3 unread');
  assert.equal(tileLabel(t.find((x) => x.view === 'feed')!), 'Feed, 120');
  assert.equal(tileLabel(t.find((x) => x.view === 'snoozed')!), 'Snoozed');
  assert.equal(t.length, 8);
  assert.equal(tileFigure(t[1]), '3');
  assert.equal(tileFigure(t.find((x) => x.view === 'feed')!), '99+');
  assert.equal(viewTiles().every((x) => x.total === 0 && x.unread === 0), true);
});
test('drawer width leaves a strip and caps at 420', () => {
  assert.equal(drawerWidth(390), 334);
  assert.equal(drawerWidth(1024), 420);
  assert.equal(drawerWidth(300), 260);
});
