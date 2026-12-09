import { test } from 'node:test';
import assert from 'node:assert/strict';
import { dropValue, fmtMb, fmtSize, iconKind, idsValue, limitMessage, over, total, uploadUrl } from './attach-core.ts';

const MB = 1024 * 1024;

test('sizes read like the server renders them', () => {
  assert.equal(fmtSize(12), '12 B');
  assert.equal(fmtSize(2048), '2 KB');
  assert.equal(fmtSize(1.5 * MB), '1.5 MB');
});

test('megabytes round up so an over-limit total never looks equal', () => {
  assert.equal(fmtMb(25 * MB), '25 MB');
  assert.equal(fmtMb(26 * MB), '26 MB');
  assert.equal(fmtMb(25 * MB + 1), '25.1 MB');
});

test('total against the limit, unknown limit never refuses', () => {
  const t = total([{ size: 10 * MB }, { size: 16 * MB }], MB);
  assert.equal(t, 27 * MB);
  assert.equal(over(t, 25 * MB), true);
  assert.equal(over(25 * MB, 25 * MB), false);
  assert.equal(over(t, 0), false);
  assert.equal(limitMessage(t, 25 * MB, 'Resend'), 'Attachments are 27 MB; Resend accepts up to 25 MB.');
});

test('ids and dropped indices serialize for the form', () => {
  assert.equal(idsValue([{ id: 'a' }, { id: 'b' }]), 'a,b');
  assert.equal(idsValue([]), '');
  assert.equal(dropValue(new Set([2, 0, 2])), '0,2');
  assert.equal(dropValue([]), '');
  assert.equal(uploadUrl('a b&c.pdf'), '/uploads?name=a%20b%26c.pdf');
});

test('icon kind by extension, then type', () => {
  assert.equal(iconKind('a.PDF', ''), 'pdf');
  assert.equal(iconKind('x.xlsx', ''), 'sheet');
  assert.equal(iconKind('noext', 'image/png'), 'image');
  assert.equal(iconKind('a.bin', 'application/octet-stream'), 'file');
});

test('sent files are remembered per outbox id and come back once', async () => {
  const { parseMeta, SentFiles } = await import('./attach-core.ts');
  const a = { id: 'u1', name: 'a.pdf', size: 5, type: 'application/pdf' };
  assert.deepEqual(parseMeta(JSON.stringify([a])), [a]);
  assert.deepEqual(parseMeta(undefined), []);
  assert.deepEqual(parseMeta('nope'), []);
  assert.deepEqual(parseMeta('{"a":1}'), []);
  const s = new SentFiles();
  s.remember('o1', [a]);
  s.remember('o2', []);
  assert.deepEqual(s.take('o1'), [a]);
  assert.deepEqual(s.take('o1'), []);
  assert.deepEqual(s.take('o2'), []);
  s.remember('o3', [a]);
  s.forget('o3');
  assert.deepEqual(s.take('o3'), []);
});
