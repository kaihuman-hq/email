import { test } from 'node:test';
import assert from 'node:assert/strict';
import { menuItems, nextItem } from './row-menu-core.ts';

test('thread row: per-thread items, read state flips with unread', () => {
  const m = menuItems({ head: false, container: 'needs-answer', unread: true });
  assert.deepEqual(Object.keys(m).sort(), ['delete-in', 'label', 'mark-read', 'more', 'spam', 'todo', 'waiting']);
  assert.equal(m.waiting, 'on');
  const r = menuItems({ head: false, container: 'feed', unread: false });
  assert.equal(r['mark-unread'], 'on');
  assert.equal(r['mark-read'], undefined);
});

test('waiting is disabled in Waiting', () => {
  assert.equal(menuItems({ head: false, container: 'waiting', unread: false }).waiting, 'off');
});

test('stack head: whole-stack items only', () => {
  const m = menuItems({ head: true, container: 'feed', unread: true });
  assert.deepEqual(Object.keys(m).sort(), ['label', 'more', 'read', 'waiting']);
});

test('arrow keys wrap, other keys are not navigation', () => {
  assert.equal(nextItem('ArrowDown', -1, 3), 0);
  assert.equal(nextItem('ArrowDown', 2, 3), 0);
  assert.equal(nextItem('ArrowUp', 0, 3), 2);
  assert.equal(nextItem('ArrowUp', -1, 3), 2);
  assert.equal(nextItem('End', 0, 3), 2);
  assert.equal(nextItem('e', 0, 3), -1);
  assert.equal(nextItem('ArrowDown', 0, 0), -1);
});

test('a right click adds the row buttons: Done (off in Done), Delete, Move', () => {
  const m = menuItems({ head: false, container: 'feed', unread: false, ctx: true });
  assert.equal(m.done, 'on'); assert.equal(m.trash, 'on'); assert.equal(m.move, 'on');
  assert.equal(menuItems({ head: true, container: 'done', unread: false, ctx: true }).done, 'off');
  assert.equal(menuItems({ head: false, container: 'feed', unread: false }).done, undefined);
});
