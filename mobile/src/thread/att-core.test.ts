import { test } from 'node:test';
import assert from 'node:assert/strict';
import { sizeText, kindOf, openMode, attLabel, safeName } from './att-core.ts';

test('sizeText', () => {
  assert.equal(sizeText(undefined), '');
  assert.equal(sizeText(900), '900 B');
  assert.equal(sizeText(184320), '180 KB');
  assert.equal(sizeText(3 * 1024 * 1024 + 300000), '3.3 MB');
});

test('kindOf by type, then by extension', () => {
  assert.equal(kindOf('application/pdf', 'a.bin'), 'PDF');
  assert.equal(kindOf('image/png', 'x'), 'Image');
  assert.equal(kindOf('application/octet-stream', 'notes.docx'), 'Word');
  assert.equal(kindOf('application/octet-stream', 'sheet.XLSX'), 'Spreadsheet');
  assert.equal(kindOf('text/calendar', 'invite.ics'), 'Calendar');
  assert.equal(kindOf('application/zip', 'a.zip'), 'Archive');
  assert.equal(kindOf('application/x-foo', 'file'), 'File');
});

test('openMode: previewable types preview, the rest share', () => {
  assert.equal(openMode('application/pdf', 'a.pdf'), 'preview');
  assert.equal(openMode('image/jpeg', 'a.jpg'), 'preview');
  assert.equal(openMode('text/plain', 'a.txt'), 'preview');
  assert.equal(openMode('application/octet-stream', 'a.docx'), 'preview');
  assert.equal(openMode('application/zip', 'a.zip'), 'share');
  assert.equal(openMode('text/html', 'a.html'), 'share');
});

test('attLabel reads kind, size and what a tap does', () => {
  assert.equal(attLabel({ n: 0, name: 'menu.pdf', type: 'application/pdf', size: 184320 }), 'menu.pdf, PDF, 180 KB, opens preview');
  assert.equal(attLabel({ n: 1, name: 'a.zip', type: 'application/zip' }), 'a.zip, Archive, opens share sheet');
});

test('safeName drops paths and control characters', () => {
  assert.equal(safeName('../../etc/passwd'), 'passwd');
  assert.equal(safeName('a\u0000b:c.pdf'), 'a_b_c.pdf');
  assert.equal(safeName(''), 'attachment');
  assert.equal(safeName('.hidden'), 'hidden');
});
