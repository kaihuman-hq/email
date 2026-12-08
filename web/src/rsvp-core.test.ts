import { test } from 'node:test';
import assert from 'node:assert/strict';
import { ANSWERS, answerLabel, confirmText, keyAnswer, pressedState, defaultSet, otherSet, isToggleKey } from './rsvp-core.ts';

test('answer labels', () => {
  assert.deepEqual(ANSWERS.map(answerLabel), ['Going', 'Maybe', 'Not going']);
});

test('optimistic state: only the chosen answer is pressed', () => {
  assert.deepEqual(pressedState('tentative'), { accepted: false, tentative: true, declined: false });
  assert.deepEqual(pressedState('accepted'), { accepted: true, tentative: false, declined: false });
});

test('shift keys map to answers, plain keys do not', () => {
  assert.equal(keyAnswer('Y', true), 'accepted');
  assert.equal(keyAnswer('T', true), 'tentative');
  assert.equal(keyAnswer('N', true), 'declined');
  assert.equal(keyAnswer('y', false), null);
  assert.equal(keyAnswer('N', false), null);
  assert.equal(keyAnswer('x', true), null);
});

test('confirm text names the path', () => {
  assert.equal(confirmText('accepted', 'Roadmap review', 'calendar'), 'Accepted · Roadmap review (Google Calendar)');
  assert.equal(confirmText('declined', 'Sync', 'outbox'), 'Declined · Sync (reply sent)');
  assert.equal(confirmText('tentative', '', 'outbox'), 'Maybe (reply sent)');
});

test('overlay set: calendar while pending, mail when answered or cancelled', () => {
  assert.equal(defaultSet('invite', false, true), 'cal');
  assert.equal(defaultSet('update', false, true), 'cal');
  assert.equal(defaultSet('invite', true, true), 'mail');
  assert.equal(defaultSet('cancelled', false, false), 'mail');
  assert.equal(otherSet('cal'), 'mail');
  assert.equal(otherSet('mail'), 'cal');
  assert.ok(isToggleKey('C', true));
  assert.ok(!isToggleKey('c', false));
});
