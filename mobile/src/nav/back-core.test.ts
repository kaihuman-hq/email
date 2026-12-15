import { test } from 'node:test';
import assert from 'node:assert/strict';
import { backTarget, rootTab, tabOf } from './back-core.ts';

test('back when the stack has a screen below', () => {
  assert.deepEqual(backTarget(true, '/today'), { kind: 'back' });
});
test('fallback when this screen was opened directly', () => {
  assert.deepEqual(backTarget(false, '/today'), { kind: 'replace', href: '/today' });
  assert.deepEqual(backTarget(false, '/list'), { kind: 'replace', href: '/list' });
});
test('root tab: only Today and Mail, default Today', () => {
  assert.equal(rootTab(undefined), '/today');
  assert.equal(rootTab(null), '/today');
  assert.equal(rootTab('/list'), '/list');
  assert.equal(rootTab('/today'), '/today');
  assert.equal(rootTab('/search'), '/today');
  assert.equal(rootTab('/compose'), '/today');
});
test('dock tab -> root href', () => {
  assert.equal(tabOf('today'), '/today');
  assert.equal(tabOf('mail'), '/list');
  assert.equal(tabOf('projects'), '/projects');
  assert.equal(tabOf('calendar'), '/calendar');
  assert.equal(tabOf('search'), null);
});
