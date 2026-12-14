import { test } from 'node:test';
import assert from 'node:assert/strict';
import { AFTER_SEND, SCOPE, START, UNDO_SECONDS, readPrefs, valueLabel } from './settings-core.ts';

test('options', () => {
  assert.deepEqual(AFTER_SEND.map((o) => o[0]), ['stay', 'done', 'waiting']);
  assert.deepEqual(UNDO_SECONDS, [5, 10, 20, 30]);
  assert.equal(START[0][0], 'today');
  assert.deepEqual(SCOPE.map((o) => o[1]), ['Mail that needs you', 'All new mail']);
});
test('readPrefs defaults and rejects junk', () => {
  assert.deepEqual(readPrefs({}), { after_send: 'stay', start: 'today', undo_seconds: 10 });
  assert.deepEqual(readPrefs({ after_send: 'done', start: 'feed', undo_seconds: 30 }), { after_send: 'done', start: 'feed', undo_seconds: 30 });
  assert.deepEqual(readPrefs({ after_send: 'x', start: 5, undo_seconds: 7 }), { after_send: 'stay', start: 'today', undo_seconds: 10 });
});
test('valueLabel falls back to the value', () => {
  assert.equal(valueLabel(AFTER_SEND, 'done'), 'Move to Done');
  assert.equal(valueLabel(AFTER_SEND, 'zzz'), 'zzz');
});
