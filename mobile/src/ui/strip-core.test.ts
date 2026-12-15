import { test } from 'node:test';
import assert from 'node:assert/strict';
import { STRIP, VIEW_ICON, pillLabel, stripItems, neighbour, badge } from './strip-core.ts';

test('strip order: screener first, containers, then pinned views', () => {
  assert.deepEqual(STRIP.slice(0, 6), ['screener', 'needs-answer', 'waiting', 'feed', 'paper-trail', 'done']);
  assert.ok(STRIP.includes('todos'));
});

test('items carry label, unread badge and the active flag', () => {
  const items = stripItems({ 'needs-answer': { total: 9, unread: 3 }, feed: { total: 4, unread: 0 } }, 'feed');
  const na = items.find((i) => i.view === 'needs-answer')!;
  assert.equal(na.label, 'Needs answer');
  assert.equal(na.badge, '3');
  assert.equal(na.active, false);
  const feed = items.find((i) => i.view === 'feed')!;
  assert.equal(feed.active, true);
  assert.equal(feed.badge, undefined);
  assert.equal(items.find((i) => i.view === 'waiting')!.badge, undefined);
});

test('screener counts senders waiting, not unread mail; it is a route, not a list', () => {
  const s = stripItems({ screener: { total: 5, unread: 2 } }, 'done').find((i) => i.view === 'screener')!;
  assert.equal(s.badge, '5');
  assert.equal(s.route, '/screener');
  assert.equal(stripItems({}, 'done').find((i) => i.view === 'done')!.route, undefined);
});

test('badge caps at 99+', () => {
  assert.equal(badge(0), undefined);
  assert.equal(badge(7), '7');
  assert.equal(badge(140), '99+');
});

test('neighbour skips the screener route and stops at the ends', () => {
  assert.equal(neighbour('needs-answer', -1), undefined);
  assert.equal(neighbour('needs-answer', 1), 'waiting');
  assert.equal(neighbour('done', 1), 'todos');
  assert.equal(neighbour(STRIP[STRIP.length - 1], 1), undefined);
});

test('every view has its own icon', () => {
  const icons = STRIP.map((v) => VIEW_ICON[v]);
  assert.equal(new Set(icons).size, STRIP.length);
  assert.equal(stripItems({}, 'feed').find((i) => i.view === 'feed')!.icon, 'lines');
});

test('screen-reader label keeps the name and the count', () => {
  const items = stripItems({ 'needs-answer': { total: 9, unread: 3 }, screener: { total: 2, unread: 0 } }, 'done');
  assert.equal(pillLabel(items.find((i) => i.view === 'needs-answer')!), 'Needs answer, 3 unread');
  assert.equal(pillLabel(items.find((i) => i.view === 'screener')!), 'Screener, 2 waiting');
  assert.equal(pillLabel(items.find((i) => i.view === 'done')!), 'Done');
});
