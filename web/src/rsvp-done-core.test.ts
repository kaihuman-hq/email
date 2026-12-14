import { test } from 'node:test';
import assert from 'node:assert/strict';
import { movedFrom, movedText, triggerDetail, undoBody } from './rsvp-done-core.ts';

test('toast text per answer', () => {
  assert.equal(movedText('accepted'), 'Accepted · moved to Done');
  assert.equal(movedText('tentative'), 'Maybe · moved to Done');
  assert.equal(movedText('declined'), 'Declined · moved to Done');
});

test('undo body moves back without a rule', () => {
  assert.equal(new URLSearchParams(undoBody('needs-answer')).toString(), 'container=needs-answer&always=0');
  assert.equal(new URLSearchParams(undoBody('feed')).toString(), 'container=feed&always=0');
});

test('moved from the JSON answer', () => {
  assert.equal(movedFrom({ moved: { from: 'needs-answer', to: 'done' } }), 'needs-answer');
  assert.equal(movedFrom({ moved: null }), null);
  assert.equal(movedFrom({}), null);
  assert.equal(movedFrom({ moved: { from: 'done', to: 'done' } }), null);
  assert.equal(movedFrom({ moved: { from: 'nonsense', to: 'done' } }), null);
});

test('reader card trigger detail', () => {
  assert.deepEqual(triggerDetail({ thrid: '1700000000000000001', from: 'feed', answer: 'declined' }), { thrid: '1700000000000000001', from: 'feed', answer: 'declined' });
  assert.equal(triggerDetail({ thrid: '', from: 'feed', answer: 'declined' }), null);
  assert.equal(triggerDetail({ thrid: '3', from: 'feed', answer: 'remove' }), null);
  assert.equal(triggerDetail(null), null);
});
