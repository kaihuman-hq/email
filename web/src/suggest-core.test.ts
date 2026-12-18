import { test } from 'node:test';
import assert from 'node:assert/strict';
import { acceptBody, actLabel, canShow } from './suggest-core.ts';

const s = { key: 'from:a@x', text: 'Always delete from X?', actions: [{ id: 'delete' }] };

test('at most 3 per day, needs a key and an action', () => {
  assert.equal(canShow(s, 0), true);
  assert.equal(canShow(s, 3), false);
  assert.equal(canShow({ ...s, actions: [] }, 0), false);
  assert.equal(canShow({ ...s, key: '' }, 0), false);
});

test('labels', () => {
  assert.equal(actLabel({ id: 'delete' }), 'Always delete');
  assert.equal(actLabel({ id: 'delete_after', days: 7 }), '7 days');
  assert.equal(actLabel({ id: 'archive' }), 'Skip the inbox');
  assert.equal(actLabel({ id: 'move', to: 'records' }), 'To Records');
});

test('accept body', () => {
  assert.deepEqual(acceptBody('k', { id: 'delete_after', days: 7 }, true), { key: 'k', action: 'delete_after', days: '7', apply: '1' });
  assert.deepEqual(acceptBody('k', { id: 'move', to: 'records' }, false), { key: 'k', action: 'move', to: 'records', apply: '0' });
});
