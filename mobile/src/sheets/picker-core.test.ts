import { test } from 'node:test';
import assert from 'node:assert/strict';
import { isAppLabel, stateOf, pickRows, toggle, diff, pickOps, createName } from './picker-core.ts';

test('app labels are hidden and refused', () => {
  for (const l of ['To do', 'Snoozed', 'Muted', 'To be deleted', 'c', 'c/feed', 'Projects/Acme', 'Delete/2026-12-24', 'Size/1MB+', 'Dev']) {
    assert.equal(isAppLabel(l, 'Dev'), true, l);
  }
  for (const l of ['Receipts', 'Travel/2026', 'cats', 'Todo']) assert.equal(isAppLabel(l, 'Dev'), false, l);
});

test('stateOf: on, off, mixed over several threads', () => {
  assert.equal(stateOf([['A'], ['A', 'B']], 'A'), 'on');
  assert.equal(stateOf([['A'], ['B']], 'A'), 'mixed');
  assert.equal(stateOf([['B'], []], 'A'), 'off');
  assert.equal(stateOf([], 'A'), 'off');
});

test('toggle: mixed and off turn on, on turns off', () => {
  assert.equal(toggle('mixed'), 'on');
  assert.equal(toggle('off'), 'on');
  assert.equal(toggle('on'), 'off');
});

test('pickRows: filter, checked first, app labels hidden, create row for a new name', () => {
  const all = [{ name: 'Receipts', hue: 30, n: 4 }, { name: 'Travel', hue: 200, n: 2 }, { name: 'To do', hue: 0, n: 9 }];
  const st = { Travel: 'on' as const };
  const r = pickRows(all, st, '');
  assert.deepEqual(r.items.map((x) => x.name), ['Travel', 'Receipts']);
  assert.equal(r.items[0]!.state, 'on');
  assert.equal(r.create, null);
  const f = pickRows(all, st, 'rec');
  assert.deepEqual(f.items.map((x) => x.name), ['Receipts']);
  assert.equal(f.create, 'rec');
  assert.equal(pickRows(all, st, 'receipts').create, null); // exists (case-insensitive)
  assert.equal(pickRows(all, st, 'To do').create, null); // app label: no create
  assert.equal(pickRows(all, st, '  ').create, null);
});

test('pickRows keeps a label created in this sheet (in state, not in the list)', () => {
  const r = pickRows([{ name: 'A', hue: 1, n: 1 }], { New: 'on' }, '');
  assert.deepEqual(r.items.map((x) => x.name), ['New', 'A']);
});

test('createName trims and collapses spaces, refuses slashes at the ends', () => {
  assert.equal(createName('  Big   trip '), 'Big trip');
  assert.equal(createName('/x'), null);
  assert.equal(createName(''), null);
});

test('diff: only changed names; mixed left alone is no change', () => {
  const start = { A: 'on', B: 'mixed', C: 'off' } as const;
  assert.deepEqual(diff(start, { A: 'off', B: 'mixed', C: 'on' }), { add: ['C'], remove: ['A'] });
  assert.deepEqual(diff(start, { A: 'on', B: 'on', C: 'off' }), { add: ['B'], remove: [] });
  assert.deepEqual(diff(start, { ...start }), { add: [], remove: [] });
  assert.deepEqual(diff({}, { New: 'on' }), { add: ['New'], remove: [] });
});

test('pickOps: one label op, none when nothing changed', () => {
  assert.deepEqual(pickOps('label', ['1', '2'], { add: ['C'], remove: ['A'] }), [{ op: 'label', ids: ['1', '2'], add: ['C'], remove: ['A'] }]);
  assert.deepEqual(pickOps('project', ['1'], { add: [], remove: [] }), []);
});

test('pickRows hides the config dev label from the list and from thread labels', () => {
  const all = [{ name: 'Code', hue: 1, n: 3 }, { name: 'Receipts', hue: 2, n: 1 }];
  const r = pickRows(all, { Code: 'on', 'To do': 'on', 'Size/1MB+': 'on' }, '', 'Code');
  assert.deepEqual(r.items.map((x) => x.name), ['Receipts']);
  assert.equal(pickRows(all, {}, 'code', 'Code').create, null);
  assert.deepEqual(pickRows(all, {}, '').items.map((x) => x.name), ['Code', 'Receipts']);
});
