import { test } from 'node:test';
import assert from 'node:assert/strict';
import { chipsOf, saveAt, schedule, toServer, fromServer, isEmpty, splitAddrs, bareAddr, validAddr, replySubject, forwardSubject, draftKey, type Form } from './draft-core.ts';

const form = (p: Partial<Form> = {}): Form => ({ to: [], cc: [], bcc: [], subject: '', body: '', mode: 'new', from: 'me@x.example', uploads: [], ...p });

test('debounce: 1.5 s after the last edit, at most 6 s after the first', () => {
  assert.equal(saveAt(null, null), null);
  assert.equal(saveAt(0, 0), 1500);
  assert.equal(saveAt(0, 1000), 2500);
  assert.equal(saveAt(0, 5800), 6000);
  const s = schedule();
  s.edit(0); s.edit(1000);
  assert.equal(s.due(2400), false);
  assert.equal(s.due(2500), true);
  for (let t = 0; t < 7000; t += 500) s.edit(t);
  assert.equal(s.due(6000), true); // typing never stopped, ceiling reached
  s.saved();
  assert.equal(s.dirty(), false);
  assert.equal(s.next(), null);
});

test('server shape round trip', () => {
  const f = form({ to: ['Ana <ana@x.example>', 'bo@y.example'], subject: 'Hi', body: 'Text', mode: 'reply_all', uploads: ['u1'] });
  const s = toServer(f, 42, 3) as { body: string; fields: Record<string, unknown>; updated_at: number; rev: number };
  assert.equal(s.fields.to, 'Ana <ana@x.example>, bo@y.example');
  assert.equal(s.fields.mode, 'all');
  assert.equal(s.updated_at, 42);
  assert.equal(s.rev, 3);
  assert.equal(s.fields.atts, 'u1'); // server reads a comma string (db/drafts.rs att_ids)
  assert.deepEqual(fromServer(s, form()), { ...f, mode: 'new' });
  assert.deepEqual(fromServer(null, f), f);
});

test('attachment ids: GET answer array wins, else the fields string', () => {
  const f = form({ uploads: ['u1', 'u2'] });
  assert.equal((toServer(f, 1).fields as Record<string, unknown>).atts, 'u1,u2');
  assert.equal('atts' in (toServer(form(), 1).fields as Record<string, unknown>), false);
  const got = { body: 'x', fields: { atts: 'u1,u2' }, atts: [{ id: 'a', name: 'n.jpg', size: 3 }, { id: 'b' }] };
  assert.deepEqual(fromServer(got, form()).uploads, ['a', 'b']);
  assert.deepEqual(fromServer({ body: 'x', fields: { atts: ' u1, ,u2' } }, form()).uploads, ['u1', 'u2']);
  assert.deepEqual(fromServer({ body: 'x', fields: {} }, form({ uploads: ['k'] })).uploads, ['k']);
});

test('empty drafts are not kept', () => {
  const opened = form({ to: ['a@x.example'], subject: 'Re: x', body: '\n\n-- \nSig' });
  assert.equal(isEmpty({ ...opened, body: '\n\n-- \nSig ' }, opened), true);
  assert.equal(isEmpty({ ...opened, body: 'Hello\n\n-- \nSig' }, opened), false);
});

test('addresses', () => {
  assert.deepEqual(splitAddrs('"Doe, Jo" <jo@x.example>, a@b.example; c@d.example\n'), ['"Doe, Jo" <jo@x.example>', 'a@b.example', 'c@d.example']);
  assert.equal(bareAddr('Ana <Ana@X.example>'), 'ana@x.example');
  assert.equal(validAddr('Ana <ana@x.example>'), true);
  assert.equal(validAddr('ana@x'), false);
  assert.equal(validAddr('a b@x.example'), false);
});

test('reply subject and keys', () => {
  assert.equal(replySubject('Hello'), 'Re: Hello');
  assert.equal(replySubject('RE: Hello'), 'RE: Hello');
  assert.equal(draftKey('77'), '77');
  assert.equal(draftKey(), 'new');
});

test('chips follow the upload ids; unknown names read "Attachment"', () => {
  const known = new Map([['a', { id: 'a', name: 'cat.jpg', size: 2048, type: 'image/jpeg' }]]);
  assert.deepEqual(chipsOf(['a', 'b'], known), [
    { id: 'a', name: 'cat.jpg', size: 2048, type: 'image/jpeg' },
    { id: 'b', name: 'Attachment', size: 0, type: '' },
  ]);
  assert.deepEqual(chipsOf([], known), []);
});

test('forward: own draft key and one Fwd: prefix', () => {
  assert.equal(draftKey('77', true), '77:fwd');
  assert.equal(draftKey(undefined, true), 'new');
  assert.equal(forwardSubject('Hello'), 'Fwd: Hello');
  assert.equal(forwardSubject('Fwd: Hello'), 'Fwd: Hello');
  assert.equal((toServer(form({ mode: 'forward' }), 1).fields as Record<string, unknown>).mode, 'forward');
});

test('the chosen project travels with the draft', () => {
  const f = { to: ['a@b.example'], cc: [], bcc: [], subject: 's', body: 'b', mode: 'new' as const, from: 'me@x.example', uploads: [], project: 'Acme' };
  const s = toServer(f, 5);
  assert.equal((s.fields as Record<string, unknown>).project, 'Acme');
  const base = { to: [], cc: [], bcc: [], subject: '', body: '', mode: 'new' as const, from: '', uploads: [] };
  assert.equal(fromServer(s, base).project, 'Acme');
  assert.equal(fromServer({ body: 'x', fields: { to: 'a@b.example' } }, base).project, undefined);
  const none = toServer({ ...f, project: '' }, 5);
  assert.equal('project' in (none.fields as object), false);
  assert.equal(isEmpty({ ...base, project: 'Acme' }, base), false);
});
