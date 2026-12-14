import { test } from 'node:test';
import assert from 'node:assert/strict';
import { parseStored, startMode, stripStart } from './session-core.ts';

test('nothing stored: ?demo=1 starts the demo and is stripped', () => {
  assert.deepEqual(startMode(null, '?demo=1&frame=1'), { start: { kind: 'demo' }, strip: true });
});
test('nothing stored: ?server= with a value or the page origin', () => {
  assert.deepEqual(startMode(null, '?server=https%3A%2F%2Fmail.example.com', 'http://127.0.0.1:8099'),
    { start: { kind: 'server', base: 'https://mail.example.com' }, strip: true });
  assert.deepEqual(startMode(null, '?server', 'http://127.0.0.1:8099'),
    { start: { kind: 'server', base: 'http://127.0.0.1:8099' }, strip: true });
});
test('a stored mode wins over the query (leave, then reload a demo URL)', () => {
  assert.deepEqual(startMode({ kind: 'server', base: 'https://a.example' }, '?demo=1'), { start: { kind: 'stored' }, strip: true });
  assert.deepEqual(startMode({ kind: 'demo' }, '?server=x'), { start: { kind: 'stored' }, strip: true });
  assert.deepEqual(startMode({ kind: 'demo' }, ''), { start: { kind: 'stored' }, strip: false });
});
test('nothing stored, no query: unpaired', () => {
  assert.deepEqual(startMode(null, ''), { start: { kind: 'none' }, strip: false });
  assert.deepEqual(startMode(null, '?frame=1&demo=0'), { start: { kind: 'none' }, strip: true });
});
test('stripStart keeps other params', () => {
  assert.equal(stripStart('?demo=1&frame=1'), '?frame=1');
  assert.equal(stripStart('?frame=1&server=x&fontScale=1.3'), '?frame=1&fontScale=1.3');
  assert.equal(stripStart('?demo=1'), '');
  assert.equal(stripStart(''), '');
});
test('parseStored', () => {
  assert.equal(parseStored(null), null);
  assert.equal(parseStored('not json'), null);
  assert.deepEqual(parseStored('{"kind":"demo"}'), { kind: 'demo' });
  assert.deepEqual(parseStored('{"kind":"server","base":"https://a.example"}'), { kind: 'server', base: 'https://a.example' });
  assert.equal(parseStored('{"kind":"server"}'), null);
});
