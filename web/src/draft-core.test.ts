import { test } from 'node:test';
import assert from 'node:assert/strict';
import { MAX_AGE, draftKey, fresh, worthSaving, type Draft } from './draft-core.ts';

const d = (p: Partial<Draft>): Draft => ({ to: '', cc: '', bcc: '', subject: '', body: '', mode: '', at: 1000, ...p });

test('one draft per new message and per thread', () => {
  assert.equal(draftKey(''), 'draft:new');
  assert.equal(draftKey('42'), 'draft:42');
  // "Edit and resend" has its own slot: a saved new mail or reply draft never fills it.
  assert.equal(draftKey('', 'ob1'), 'draft:resend:ob1');
  assert.equal(draftKey('42', 'ob1'), 'draft:resend:ob1');
});

test('only text the user wrote is worth saving (a signature alone is not)', () => {
  const sig = { body: '\n\n-- \nAnn', subject: '' };
  assert.equal(worthSaving(d({}), sig), false);
  assert.equal(worthSaving(d({ body: '\n\n-- \nAnn' }), sig), false);
  assert.equal(worthSaving(d({ body: 'Hi\n\n-- \nAnn' }), sig), true);
  assert.equal(worthSaving(d({ subject: 'Plan' }), sig), true);
  // A reply opens with "Re: …": that alone is not a draft.
  assert.equal(worthSaving(d({ subject: 'Re: x' }), { body: '', subject: 'Re: x' }), false);
});

test('old drafts are dropped', () => {
  assert.equal(fresh(d({ at: 1000 }), 1000 + MAX_AGE - 1), true);
  assert.equal(fresh(d({ at: 1000 }), 1000 + MAX_AGE + 1), false);
  assert.equal(fresh(null, 0), false);
});
