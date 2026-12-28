import { test } from 'node:test';
import assert from 'node:assert/strict';
import { keepable, KEEP_MAX, toBuild } from './view-park-core.ts';

test('thread lists and the Overview are kept; other views are built again', () => {
  for (const u of ['/containers/needs-answer', '/containers/feed?stack=1', '/view/todos', '/overview', '/today?tzo=-60']) assert.ok(keepable(u), u);
  // The Screener decides rows with its own layout; search, zen, calendar and settings change per visit.
  for (const u of ['/containers/screener', '/search?q=x', '/zen', '/categories', '/calendar', '/home', '']) assert.ok(!keepable(u), u);
});

test('a few views at most', () => {
  assert.ok(KEEP_MAX >= 2 && KEEP_MAX <= 6);
});

test('a view fetched ahead is built once, never the one on screen', () => {
  const kept = new Set(['/containers/feed']);
  assert.ok(toBuild('/overview', '/containers/needs-answer', kept));
  assert.ok(!toBuild('/containers/feed', '/containers/needs-answer', kept), 'already kept');
  assert.ok(!toBuild('/overview', '/overview', kept), 'on screen');
  assert.ok(!toBuild('/zen', '/overview', kept), 'not keepable');
});
