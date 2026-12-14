import { test } from 'node:test';
import assert from 'node:assert/strict';
import { toggleSel, announce, bulkOps, labelLists } from './select-core.ts';

test('toggleSel adds and removes, keeps order', () => {
  let s: string[] = [];
  s = toggleSel(s, '1'); s = toggleSel(s, '2'); s = toggleSel(s, '3');
  assert.deepEqual(s, ['1', '2', '3']);
  assert.deepEqual(toggleSel(s, '2'), ['1', '3']);
});

test('announce', () => {
  assert.equal(announce(0), 'Selection ended');
  assert.equal(announce(1), '1 selected');
  assert.equal(announce(3), '3 selected');
});

test('bulkOps: done, done view goes back, delete, move', () => {
  assert.deepEqual(bulkOps('done', ['1', '2'], 'feed'), { ops: [{ op: 'done', ids: ['1', '2'] }], label: '2 done' });
  assert.deepEqual(bulkOps('done', ['1'], 'done'), { ops: [{ op: 'move', ids: ['1'], to: 'needs-answer' }], label: 'Back to Needs answer' });
  assert.deepEqual(bulkOps('trash', ['1', '2', '3'], 'feed'), { ops: [{ op: 'trash', ids: ['1', '2', '3'] }], label: '3 deleted' });
  assert.deepEqual(bulkOps({ move: 'waiting' }, ['1'], 'feed'), { ops: [{ op: 'move', ids: ['1'], to: 'waiting' }], label: 'Moved to Waiting' });
});

test('labelLists: label lists of the selected threads', () => {
  const ts = [{ id: '1', labels: ['A'] }, { id: '2', labels: [] }, { id: '3', labels: ['B'] }];
  assert.deepEqual(labelLists(ts as any, ['1', '3']), [['A'], ['B']]);
});
