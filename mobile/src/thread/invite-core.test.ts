import { test } from 'node:test';
import assert from 'node:assert/strict';
import { inviteWhen, inviteMode, answerWord, rsvpPill, rsvpUndo, ANSWERS } from './invite-core.ts';

const inv = (o = {}) => ({ title: 'Design review', start: Date.UTC(2026, 11, 16, 9) / 1000, end: Date.UTC(2026, 11, 16, 10) / 1000,
  all_day: false, cancelled: false, can_answer: true, ...o });

test('inviteWhen: local times by the given offset, all day', () => {
  // Berlin in winter: getTimezoneOffset = -60
  assert.equal(inviteWhen(inv(), -60), 'Wed 16 Dec, 10:00–11:00');
  assert.equal(inviteWhen(inv({ all_day: true }), -60), 'Wed 16 Dec, all day');
  assert.equal(inviteWhen(inv({ end: Date.UTC(2026, 11, 17, 9) / 1000 }), -60), 'Wed 16 Dec, 10:00 – Thu 17 Dec, 10:00');
});

test('inviteMode', () => {
  assert.equal(inviteMode(inv()), 'answer');
  assert.equal(inviteMode(inv({ cancelled: true })), 'cancelled');
  assert.equal(inviteMode(inv({ can_answer: false })), 'readonly');
});

test('answers and pill text', () => {
  assert.deepEqual(ANSWERS.map((a) => a.label), ['Accept', 'Maybe', 'Decline']);
  assert.equal(answerWord('yes'), 'Accepted');
  assert.equal(rsvpPill('yes', { from: 'needs-answer', to: 'done' }), 'Accepted · moved to Done');
  assert.equal(rsvpPill('maybe', null), 'Maybe');
  assert.equal(rsvpPill('no', { from: 'feed', to: 'done' }), 'Declined · moved to Done');
});

test('rsvpUndo moves the thread back, the answer stays', () => {
  assert.deepEqual(rsvpUndo('7', { from: 'needs-answer', to: 'done' }), [{ op: 'move', ids: ['7'], to: 'needs-answer', always: false }]);
  assert.equal(rsvpUndo('7', null), undefined);
});
