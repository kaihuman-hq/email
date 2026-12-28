import { test } from 'node:test';
import assert from 'node:assert/strict';
import { keepable, KEEP_MAX } from './view-park-core.ts';

test('thread lists and the Overview are kept; other views are built again', () => {
  for (const u of ['/containers/needs-answer', '/containers/feed?stack=1', '/view/todos', '/overview', '/today?tzo=-60']) assert.ok(keepable(u), u);
  // The Screener decides rows with its own layout; search, zen, calendar and settings change per visit.
  for (const u of ['/containers/screener', '/search?q=x', '/zen', '/categories', '/calendar', '/home', '']) assert.ok(!keepable(u), u);
});

test('a few views at most', () => {
  assert.ok(KEEP_MAX >= 2 && KEEP_MAX <= 6);
});
