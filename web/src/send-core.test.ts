import { test } from 'node:test';
import assert from 'node:assert/strict';
import { bodyText, check, mentionsAttachment, badAddresses, type SendInput } from './send-core.ts';

const f = (p: Partial<SendInput>): SendInput => ({ to: 'a@b.com', cc: '', bcc: '', subject: 'Hi', body: 'text', hasFile: false, ...p });

test('attachment words, English and German', () => {
  for (const w of ['see attached', 'I attach the file', 'Attachment below', 'anbei die Datei', 'im Anhang', 'Siehe Anhang'])
    assert.ok(mentionsAttachment(w), w);
  for (const w of ['detach nothing', 'hello', 'anhand der Zahlen']) assert.ok(!mentionsAttachment(w), w);
});

test('quote and signature are not scanned', () => {
  const body = 'Thanks!\n\n-- \nSent with attachments in mind\n';
  assert.equal(bodyText(body), 'Thanks!\n');
  assert.ok(!mentionsAttachment(bodyText('ok\n\nOn Mon, Bob wrote:\n> see attached')));
  assert.ok(!mentionsAttachment(bodyText('ok\n> see attached')));
  assert.ok(mentionsAttachment(bodyText('see attached\n\n-- \nsig')));
});

test('missing file only matters when no file is attached', () => {
  assert.deepEqual(check(f({ body: 'see attached' })).confirm, ['attachment']);
  assert.deepEqual(check(f({ body: 'see attached', hasFile: true })).confirm, []);
});

test('empty subject asks, a subject does not', () => {
  assert.deepEqual(check(f({ subject: '  ' })).confirm, ['subject']);
  assert.deepEqual(check(f({ subject: 'x' })).confirm, []);
  assert.deepEqual(check(f({ subject: '', body: 'anbei' })).confirm, ['subject', 'attachment']);
});

test('bad addresses block with the field named', () => {
  assert.deepEqual(badAddresses('a@b.com, Bob <bob@x.org>; c@d.de'), []);
  assert.deepEqual(badAddresses('a@b.com, nobody, John Smith'), ['nobody', 'John Smith']);
  assert.deepEqual(badAddresses('a@ b.com'), ['a@ b.com']);
  const r = check(f({ to: 'x', cc: 'ok@a.b', bcc: 'y z' }));
  assert.deepEqual(r.block.map((b) => b.field), ['to', 'bcc']);
  assert.equal(r.block[0]!.bad[0], 'x');
});

test('separate: emails counts To addresses, 0 when off', () => {
  const i: SendInput = { to: 'a@x.com, b@x.com', cc: '', bcc: '', subject: 's', body: 'b', hasFile: false };
  assert.equal(check({ ...i, separate: true }).emails, 2);
  assert.equal(check(i).emails, 0);
  assert.equal(check({ ...i, to: 'a@x.com', separate: true }).emails, 0);
});
