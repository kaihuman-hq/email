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
  assert.deepEqual(readPrefs({}), { after_send: 'stay', start: 'today', undo_seconds: 10, feed_expire_days: '0', records_expire_days: '0', sweep_at: '' });
  assert.deepEqual(readPrefs({ after_send: 'done', start: 'feed', undo_seconds: 30 }), { after_send: 'done', start: 'feed', undo_seconds: 30, feed_expire_days: '0', records_expire_days: '0', sweep_at: '' });
  assert.deepEqual(readPrefs({ after_send: 'x', start: 5, undo_seconds: 7 }), { after_send: 'stay', start: 'today', undo_seconds: 10, feed_expire_days: '0', records_expire_days: '0', sweep_at: '' });
});
test('valueLabel falls back to the value', () => {
  assert.equal(valueLabel(AFTER_SEND, 'done'), 'Move to Done');
  assert.equal(valueLabel(AFTER_SEND, 'zzz'), 'zzz');
});

test('inbox-zero prefs: numbers from the server, junk falls back to off', () => {
  const p = readPrefs({ feed_expire_days: 7, records_expire_days: 30, sweep_at: '09:00' });
  assert.equal(p.feed_expire_days, '7');
  assert.equal(p.records_expire_days, '30');
  assert.equal(p.sweep_at, '09:00');
  const q = readPrefs({ feed_expire_days: 5, records_expire_days: 'x', sweep_at: '25:00' });
  assert.deepEqual([q.feed_expire_days, q.records_expire_days, q.sweep_at], ['0', '0', '']);
});
