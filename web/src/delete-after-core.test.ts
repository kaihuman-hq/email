import test from 'node:test';
import assert from 'node:assert/strict';
import { dayLabel, formFor, parseDays, shortDate, toastText, undoPlan } from './delete-after-core.ts';

test('parseDays', () => {
  assert.equal(parseDays('45'), 45);
  assert.equal(parseDays('3w'), 21);
  assert.equal(parseDays('2m'), 60);
  assert.equal(parseDays('1 year'), 365);
  assert.equal(parseDays('10d'), 10);
  for (const bad of ['', '0', 'abc', '4000', '-3', '1.5']) assert.equal(parseDays(bad), null, bad);
});
test('labels and dates', () => {
  assert.equal(dayLabel(14), '2 weeks');
  assert.equal(dayLabel(45), '45 days');
  assert.equal(dayLabel(1), '1 day');
  assert.equal(shortDate('2027-03-14'), '14 Mar');
  assert.equal(shortDate('x'), '');
  assert.equal(toastText(1, 30), 'Conversation will be deleted in 1 month');
  assert.equal(toastText(3, 45), '3 conversations will be deleted in 45 days');
});
test('undo plan and forms', () => {
  assert.deepEqual(undoPlan({ 1: 'feed', 2: 'waiting' }), [{ id: '1', restore: 'feed' }, { id: '2', restore: 'waiting' }]);
  assert.equal(formFor({ ids: ['1', '2'], days: 14 }).toString(), 'ids=1%2C2&days=14');
  assert.equal(formFor({ cancel: true, restore: 'feed' }).toString(), 'cancel=1&restore=feed');
  assert.equal(formFor({ cancel: true }).toString(), 'cancel=1');
});
