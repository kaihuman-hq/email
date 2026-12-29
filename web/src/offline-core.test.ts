import { test } from 'node:test';
import assert from 'node:assert/strict';
import { outcome, queueable, sendLabel, waitText } from './offline-core.ts';

test('replay outcomes', () => {
  assert.equal(outcome('network', 'action'), 'wait');
  assert.equal(outcome(503, 'send'), 'wait');
  assert.equal(outcome(429, 'action'), 'wait');
  assert.equal(outcome(409, 'send'), 'wait', 'first try of the same key still running');
  assert.equal(outcome(409, 'action'), 'refused', 'e.g. too late to undo a delete');
  assert.equal(outcome(401, 'send'), 'signed-out');
  assert.equal(outcome(200, 'send'), 'sent');
  assert.equal(outcome(204, 'action'), 'sent');
  assert.equal(outcome(404, 'draft'), 'sent');
  assert.equal(outcome(400, 'send'), 'refused');
  assert.equal(outcome(500, 'action'), 'refused');
});

test('only own thread writes, sends and draft deletes are queued', () => {
  assert.equal(queueable('POST', '/send'), 'send');
  assert.equal(queueable('POST', '/threads/12/container'), 'action');
  assert.equal(queueable('POST', '/threads/12/trash'), 'action');
  assert.equal(queueable('POST', '/threads/12/read'), 'action');
  assert.equal(queueable('DELETE', '/drafts/t%3A12'), 'draft');
  assert.equal(queueable('POST', '/groups/move'), null);
  assert.equal(queueable('POST', '/rules'), null);
  assert.equal(queueable('POST', '/settings'), null);
  assert.equal(queueable('GET', '/threads/12'), null);
  assert.equal(queueable('POST', '/threads/12/ai/draft'), null);
});

test('banner text counts what waits', () => {
  assert.equal(waitText([]), '');
  assert.equal(waitText([{ kind: 'send' }]), '1 mail waits');
  assert.equal(waitText([{ kind: 'send' }, { kind: 'send' }, { kind: 'action' }]), '2 mails wait, 1 change waits');
  assert.equal(waitText([{ kind: 'send', refused: 'x' }, { kind: 'draft' }]), '');
});

test('send label names the first recipient', () => {
  assert.equal(sendLabel('to=ana%40x.com&subject=Hi'), 'to ana@x.com');
  assert.equal(sendLabel('to=Ana+%3Cana%40x.com%3E%2C+b%40y.com%2C+c%40z.com'), 'to ana@x.com and 2 more');
  assert.equal(sendLabel('subject=Hi'), '');
});
