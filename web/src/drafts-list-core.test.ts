import assert from 'node:assert/strict';
import { test } from 'node:test';
import { draftUrl, isNewKey, newDrafts, react, rowLabel } from './drafts-list-core.ts';

test('new keys only', () => {
  assert.ok(isNewKey('new') && isNewKey('new:123'));
  assert.ok(!isNewKey('42') && !isNewKey('new:') && !isNewKey('new:1x') && !isNewKey('resend:x'));
});
test('newDrafts keeps new-mail rows in order', () => {
  const r = (key: string) => ({ key, subject: 's', to: '', updated_at: 1, origin: 'local' });
  assert.deepEqual(newDrafts([r('new:2'), r('77'), r('new')]).map((d) => d.key), ['new:2', 'new']);
  assert.deepEqual(newDrafts(null), []);
});
test('rowLabel', () => {
  assert.deepEqual(rowLabel({ key: 'new', subject: ' ', to: 'a@x', updated_at: 1, origin: 'gmail' }), { label: '(no subject)', desc: 'to a@x · from Gmail' });
  assert.equal(rowLabel({ key: 'new', subject: 'Hi', to: '', updated_at: 1, origin: 'local' }).desc, 'no recipient');
});
test('draftUrl', () => {
  assert.equal(draftUrl('new:9'), '/compose?draft=new%3A9');
  assert.equal(draftUrl('new'), '/compose');
  assert.equal(draftUrl('new:x"'), '/compose');
});
test('react', () => {
  assert.equal(react('imported', false), 'apply');
  assert.equal(react('imported', true), 'ask-imported');
  assert.equal(react('dropped', false), 'ask-dropped');
  assert.equal(react('dropped', true), 'ask-dropped');
});
