import { test } from 'node:test';
import assert from 'node:assert/strict';
import { firstName, intro } from './intro-core.ts';

const f = { to: 'Maya Lin <maya@x.com>, bo@y.com', cc: 'cy@z.com', bcc: '', body: '\n\n-- \nAnn' };

test('introducer moves from To to Bcc, the body thanks them', () => {
  const r = intro(f, 'maya@x.com', 'Maya Lin');
  assert.equal(r.to, 'bo@y.com');
  assert.equal(r.cc, 'cy@z.com');
  assert.equal(r.bcc, 'maya@x.com');
  assert.ok(r.body.startsWith('Thanks Maya (moved to Bcc)!\n\n'));
  assert.ok(r.body.endsWith('-- \nAnn'));
});

test('idempotent, case-insensitive, Cc fills an empty To', () => {
  const once = intro({ to: 'MAYA@x.com', cc: 'bo@y.com', bcc: '', body: '' }, 'maya@x.com', '');
  assert.equal(once.to, 'bo@y.com');
  assert.equal(once.cc, '');
  assert.ok(once.body.startsWith('Thanks maya '));
  assert.deepEqual(intro(once, 'maya@x.com', ''), once);
});

test('first name from name, else address', () => {
  assert.equal(firstName('Maya Lin', 'm@x'), 'Maya');
  assert.equal(firstName('', 'bo@x.com'), 'bo');
});
