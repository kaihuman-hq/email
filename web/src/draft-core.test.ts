import { test } from 'node:test';
import assert from 'node:assert/strict';
import { MAX_AGE, draftMode, draftKey, fresh, worthSaving, type Draft } from './draft-core.ts';

const d = (p: Partial<Draft>): Draft => ({ to: '', cc: '', bcc: '', subject: '', body: '', mode: '', at: 1000, ...p });

test('one draft per new message and per thread', () => {
  assert.equal(draftKey(''), 'draft:new');
  assert.equal(draftKey('42'), 'draft:42');
  assert.equal(draftKey('42', '', 'agent:ab12:3'), 'draft:agent:ab12:3');
  assert.equal(draftKey('', '', 'agent:ab12:x'), 'draft:new');
  // "Edit and resend" has its own slot: a saved new mail or reply draft never fills it.
  assert.equal(draftKey('', 'ob1'), 'draft:resend:ob1');
  assert.equal(draftKey('42', 'ob1'), 'draft:resend:ob1');
  assert.equal(draftKey('', '', 'new:7'), 'draft:new:7');
  assert.equal(draftKey('', '', 'x'), 'draft:new');
  assert.equal(draftKey('42', '', 'new:7'), 'draft:42');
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

import { debounce, fromServer, reconcile, serverKey, toServer } from './draft-core.ts';

const s = (at: number, body = 'srv') => ({ body, fields: { to: 'a@x.example' }, updated_at: at });

test('server key drops the prefix', () => {
  assert.equal(serverKey('draft:42'), '42');
  assert.equal(serverKey('draft:resend:ob1'), 'resend:ob1');
});

test('server shape round trip', () => {
  const x = d({ to: 'a', subject: 'S', body: 'B', mode: 'all', at: 7 });
  assert.deepEqual(fromServer(toServer(x)), { ...x, sv: 7 });
});

test('a newer server copy replaces the text only when nothing was typed since the open', () => {
  assert.equal(reconcile(d({ at: 10 }), s(20), false), 'take');
  assert.equal(reconcile(d({ at: 10 }), s(20), true), 'keep');
  assert.equal(reconcile(null, s(20), false), 'take');
});

test('older or equal server copies: push the local one, or do nothing', () => {
  assert.equal(reconcile(d({ at: 30 }), s(20), false), 'push');
  assert.equal(reconcile(d({ at: 20, sv: 20 }), s(20), false), 'keep');
});

test('gone on the server: dropped when it was synced, pushed when it never was (offline)', () => {
  assert.equal(reconcile(d({ at: 20, sv: 20 }), null, false), 'drop');
  assert.equal(reconcile(d({ at: 20, sv: 20 }), null, true), 'keep');
  assert.equal(reconcile(d({ at: 25, sv: 20 }), null, false), 'push');
  assert.equal(reconcile(d({ at: 20 }), null, false), 'push');
  assert.equal(reconcile(null, null, false), 'keep');
});

test('debounce: one call after the quiet time, flush runs a pending call at once', (t) => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  let n = 0;
  const b = debounce(() => { n++; }, 2000);
  b.call(); t.mock.timers.tick(1500); b.call(); t.mock.timers.tick(1500);
  assert.equal(n, 0);
  t.mock.timers.tick(500);
  assert.equal(n, 1);
  b.flush();
  assert.equal(n, 1, 'nothing pending');
  b.call(); b.flush();
  assert.equal(n, 2);
  t.mock.timers.tick(5000);
  assert.equal(n, 2);
});

test('draftMode: explicit Reply all / Forward wins over the saved mode (v23 C5)', () => {
  assert.equal(draftMode('all', 'reply'), 'all');
  assert.equal(draftMode('forward', 'reply'), 'forward');
  assert.equal(draftMode('reply', 'all'), 'all');
  assert.equal(draftMode('reply', ''), 'reply');
  assert.equal(draftMode('', ''), '');
});

// fix WP-2: revisions and attachments.
const sr = (rev: number, body = 'srv', at = 1) => ({ body, fields: { to: 'a@x.example' }, updated_at: at, rev });

test('rev: equal revs push unsynced edits or keep; a newer server rev is taken or is a conflict', () => {
  assert.equal(reconcile(d({ at: 9, sv: 9, rev: 2 }), sr(2), false), 'keep');
  assert.equal(reconcile(d({ at: 10, sv: 9, rev: 2 }), sr(2), false), 'push');
  // Another device wrote (rev 3); nothing unsynced here: take it, unless typing started.
  assert.equal(reconcile(d({ at: 9, sv: 9, rev: 2 }), sr(3, 'srv', 1), false), 'take');
  assert.equal(reconcile(d({ at: 9, sv: 9, rev: 2 }), sr(3), true), 'conflict');
  // Unsynced edits here and a newer rev there, whatever the clocks say: ask.
  assert.equal(reconcile(d({ at: 10, sv: 9, rev: 2 }), sr(3, 'srv', 1), false), 'conflict');
  // Same text: nothing to ask.
  assert.equal(reconcile(d({ at: 10, sv: 9, rev: 2, body: 'srv' }), sr(3), false), 'take');
});

test('toServer sends the base rev and the upload ids; fromServer keeps rev and files', () => {
  const att = { id: 'u1', name: 'a.pdf', size: 3, type: 'application/pdf' };
  const x = d({ body: 'B', at: 7, rev: 4, atts: [att], from: 'me@x.example' });
  const s2 = toServer(x);
  assert.equal(s2.rev, 4);
  assert.equal(s2.fields?.atts, 'u1');
  assert.equal(s2.fields?.from, 'me@x.example');
  const back = fromServer({ ...s2, rev: 5, atts: [att] });
  assert.equal(back.rev, 5);
  assert.deepEqual(back.atts, [att]);
  assert.equal(back.from, 'me@x.example');
});

test('a draft with only files is worth saving', () => {
  const att = { id: 'u1', name: 'a.pdf', size: 3, type: 'application/pdf' };
  assert.equal(worthSaving(d({ atts: [att] }), { body: '', subject: '' }), true);
  assert.equal(worthSaving(d({ atts: [] }), { body: '', subject: '' }), false);
});

import { sameDraft } from './draft-core.ts';
test('sameDraft ignores clocks and revs, sees text, From and files', () => {
  const att = { id: 'u1', name: 'a', size: 1, type: 'x/y' };
  assert.equal(sameDraft(d({ body: 'x', at: 1, sv: 1, rev: 2 }), d({ body: 'x', at: 9 })), true);
  assert.equal(sameDraft(d({ body: 'x' }), d({ body: 'y' })), false);
  assert.equal(sameDraft(d({ from: 'a' }), d({ from: 'b' })), false);
  assert.equal(sameDraft(d({ atts: [att] }), d({})), false);
  assert.equal(sameDraft(d({ atts: [] }), d({})), true);
});

test('separate survives the server round trip', () => {
  const d = { to: 'a@x, b@x', cc: '', bcc: '', subject: '', body: 'hi', mode: '', at: 5, separate: true };
  assert.equal(toServer(d).fields?.separate, '1');
  assert.equal(fromServer(toServer(d)).separate, true);
  assert.equal(fromServer(toServer({ ...d, separate: false })).separate, undefined);
  assert.equal(sameDraft(d, { ...d, separate: false }), false);
});
