import { test } from 'node:test';
import assert from 'node:assert/strict';
import { advanceTarget, neighbours, type Item } from './advance-core.ts';

const t = (id: string): Item => ({ id, head: false });
const h = (id: string): Item => ({ id, head: true });

test('next / previous / list', () => {
  const r = [t('1'), t('2'), t('3')];
  assert.equal(advanceTarget(r, '2', 'next'), '3');
  assert.equal(advanceTarget(r, '2', 'previous'), '1');
  assert.equal(advanceTarget(r, '2', 'list'), null);
});

test('last row goes back to the list (no wrap)', () => {
  const r = [t('1'), t('2')];
  assert.equal(advanceTarget(r, '2', 'next'), null);
  assert.equal(advanceTarget(r, '1', 'previous'), null);
});

test('stack heads are skipped (a stack cannot be opened as a thread)', () => {
  const r = [t('1'), h('s'), t('2'), h('s2'), t('3')];
  assert.equal(advanceTarget(r, '1', 'next'), '2');
  assert.equal(advanceTarget(r, '2', 'next'), '3');
  assert.equal(advanceTarget(r, '3', 'previous'), '2');
  assert.equal(advanceTarget([t('1'), h('s')], '1', 'next'), null);
});

test('unknown current id or unknown pref', () => {
  assert.equal(advanceTarget([t('1')], 'x', 'next'), null);
  assert.equal(advanceTarget([t('1'), t('2')], '1', 'bogus'), '2'); // default `next`
});

test('neighbours: thread rows around the cursor, not stacks', () => {
  const r = [t('1'), h('s'), t('2'), t('3')];
  assert.deepEqual(neighbours(r, '2'), ['2', '1', '3']);
  assert.deepEqual(neighbours(r, 's'), ['1', '2']);
  assert.deepEqual(neighbours(r, '3'), ['3', '2']);
  assert.deepEqual(neighbours([], '3'), []);
});
