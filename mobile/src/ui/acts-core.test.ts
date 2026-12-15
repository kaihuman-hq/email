import { test } from 'node:test';
import assert from 'node:assert/strict';
import { allOk, canLater, doneOps, trashOps } from './acts-core.ts';
import type { Stack, Thread } from '../api/types.ts';

const th = (container: Thread['container']): Thread => ({
  t: 'thread', id: '7', subject: '', snippet: '', at: 0, unread: false, n: 1, container,
  from: { name: '', addr: '', mine: false }, att: false, needs: false, labels: [],
  state: { todo: false, aside: false, muted: false },
});
const stack = { t: 'stack', key: 'k', title: 't', kind: 'x', n: 3, unread: 0, at: 0, newest: th('feed') } as Stack;

test('done moves back only in the done view', () => {
  assert.deepEqual(doneOps(th('done'), 'done'), [{ op: 'move', ids: ['7'], to: 'needs-answer' }]);
  assert.deepEqual(doneOps(th('done'), 'todos'), [{ op: 'done', ids: ['7'] }]);
  assert.deepEqual(doneOps(th('done'), 'needs-answer'), [{ op: 'done', ids: ['7'] }]);
  assert.deepEqual(doneOps(th('feed'), 'feed'), [{ op: 'done', ids: ['7'] }]);
});
test('stack done uses the stack container', () => {
  assert.deepEqual(doneOps(stack, 'feed'), [{ op: 'stack_done', key: 'k', from: 'feed' }]);
});
test('later and allOk', () => {
  assert.equal(canLater(stack), false);
  assert.equal(canLater(th('feed')), true);
  assert.equal(allOk(null), false);
  assert.equal(allOk({ results: [{ ok: true }, { ok: false }] }), false);
  assert.equal(allOk({ results: [{ ok: true }] }), true);
});

test('trash ops for a thread and a stack', () => {
  assert.deepEqual(trashOps(th('feed')), [{ op: 'trash', ids: ['7'] }]);
  assert.deepEqual(trashOps(stack), [{ op: 'stack_trash', key: 'k', from: 'feed' }]);
});
