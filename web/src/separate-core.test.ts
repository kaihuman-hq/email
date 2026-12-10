import { test } from 'node:test';
import assert from 'node:assert/strict';
import { active, addresses, confirmText, offer, summaryLine, summarySeparate, toastText } from './islands/separate-core.ts';

test('offer needs 2+ To addresses', () => {
  assert.equal(offer(''), false);
  assert.equal(offer('a@x.com'), false);
  assert.equal(offer('a@x.com, '), false);
  assert.equal(offer('a@x.com, b@x.com'), true);
  assert.equal(offer('Bo <b@x.com>; c@x.com'), true);
});
test('active: on, 2+ To, Cc and Bcc empty', () => {
  assert.equal(active(true, 'a@x, b@x', '', ''), true);
  assert.equal(active(false, 'a@x, b@x', '', ''), false);
  assert.equal(active(true, 'a@x', '', ''), false);
  assert.equal(active(true, 'a@x, b@x', 'c@x', ''), false);
  assert.equal(active(true, 'a@x, b@x', '', ' , '), true);
  assert.deepEqual(addresses(' a@x ,, b@x;'), ['a@x', 'b@x']);
});
test('summary names the recipients', () => {
  assert.equal(summarySeparate('a@x.com, Bo <b@x.com>'), '2 separate emails to a@x.com, b@x.com');
  assert.equal(summarySeparate('a@x, b@x, c@x, d@x, e@x'), '5 separate emails to a@x, b@x, c@x +2 more');
  assert.equal(summaryLine('a@x, b@x'), 'Plain text + HTML · 2 separate emails to a@x, b@x · new conversations');
});
test('texts', () => {
  assert.equal(confirmText(3), 'This sends 3 separate emails, one per recipient.');
  assert.equal(toastText(3, 9), 'Sending 3 emails… 9s ');
});
test('toast reads the count once', async () => {
  const m = await import('./islands/separate-core.ts');
  m.noteSending(3);
  assert.equal(m.takeSending(), 3);
  assert.equal(m.takeSending(), 0);
});
