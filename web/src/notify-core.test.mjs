// Run: node --experimental-strip-types --test src/notify-core.test.mjs
import test from 'node:test';
import assert from 'node:assert/strict';
import { badgeTitle, collapse, parsePref, shouldAlert } from './notify-core.ts';

const mk = (n, notify = true) => ({
  thrid: String(n),
  info: { notify, from: `P${n}`, subject: `S${n}`, snippet: `sn${n}`, badge: 0 },
});

test('one notification per thread up to 3', () => {
  const r = collapse([mk(1), mk(2), mk(3)]);
  assert.equal(r.length, 3);
  assert.deepEqual(r[0], { title: 'P1', body: 'S1\nsn1', thrid: '1' });
});
test('burst of 4+ collapses', () => {
  const r = collapse([mk(1), mk(2), mk(3), mk(4), mk(5)]);
  assert.equal(r.length, 1);
  assert.equal(r[0].title, '5 new emails');
  assert.equal(r[0].body, 'P1, P2, P3 and others');
  assert.equal(r[0].thrid, undefined);
});
test('skips threads the server declined; empty -> none', () => {
  assert.equal(collapse([mk(1, false), mk(2, false)]).length, 0);
  assert.equal(collapse([mk(1, false), mk(2), mk(3), mk(4), mk(5)]).length, 4 > 3 ? 1 : 0);
  assert.equal(collapse([mk(1, false), mk(2)]).length, 1);
});
test('visible + focused is quiet', () => {
  assert.equal(shouldAlert(true, true), false);
  assert.equal(shouldAlert(true, false), true);
  assert.equal(shouldAlert(false, false), true);
});
test('title badge and pref', () => {
  assert.equal(badgeTitle('mail', 0), 'mail');
  assert.equal(badgeTitle('mail', 3), '(3) mail');
  assert.equal(badgeTitle('mail', 250), '(99+) mail');
  assert.equal(parsePref('on'), true);
  assert.equal(parsePref(null), false);
});
