import { test } from 'node:test';
import assert from 'node:assert/strict';
import { boxAction, recentStep, shouldRecord } from './search-core.ts';

const base = { hintsOpen: false, hintSel: -1, recentOpen: false, recentSel: -1, recentN: 0 };

test('recentStep wraps through none', () => {
  assert.equal(recentStep(-1, 3, 'ArrowDown'), 0);
  assert.equal(recentStep(2, 3, 'ArrowDown'), -1);
  assert.equal(recentStep(-1, 3, 'ArrowUp'), 2);
  assert.equal(recentStep(0, 3, 'ArrowUp'), -1);
  assert.equal(recentStep(-1, 0, 'ArrowDown'), -1);
});

test('shouldRecord: once per query, not trivial ones', () => {
  assert.equal(shouldRecord('invoice', ''), true);
  assert.equal(shouldRecord('  invoice ', 'invoice'), false);
  assert.equal(shouldRecord('a', ''), false);
  assert.equal(shouldRecord('   ', ''), false);
});

test('slash in the box selects its text', () => {
  assert.equal(boxAction('/', base), 'select-all');
});

test('Enter and ArrowDown go to the list', () => {
  assert.equal(boxAction('Enter', base), 'focus-list');
  assert.equal(boxAction('ArrowDown', base), 'focus-list');
  assert.equal(boxAction('ArrowUp', base), 'none');
});

test('open hints own the keys', () => {
  assert.equal(boxAction('ArrowDown', { ...base, hintsOpen: true }), 'none');
  assert.equal(boxAction('Enter', { ...base, hintsOpen: true, hintSel: 1 }), 'none');
});

test('recent list: arrows move, Enter picks, Esc hides', () => {
  const r = { ...base, recentOpen: true, recentN: 3 };
  assert.equal(boxAction('ArrowDown', r), 'recent-move');
  assert.equal(boxAction('ArrowUp', r), 'recent-move');
  assert.equal(boxAction('Enter', r), 'focus-list');
  assert.equal(boxAction('Enter', { ...r, recentSel: 1 }), 'recent-pick');
  assert.equal(boxAction('Escape', r), 'recent-hide');
  assert.equal(boxAction('Escape', base), 'none');
});
