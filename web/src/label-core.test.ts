import { test } from 'node:test';
import assert from 'node:assert/strict';
import { rankLabels } from './label-core.ts';

const names = ['Receipts', 'Finance', 'Infra', 'Fin', 'Refinance', 'Family'];

test('exact, then prefix, then substring, then create last', () => {
  const r = rankLabels(['Finance', 'Refinance', 'Infra', 'Finland'], 'fin');
  assert.deepEqual(r.map((x) => x.name), ['Finance', 'Finland', 'Refinance', 'fin']);
  assert.deepEqual(r.map((x) => x.create), [false, false, false, true]);
});

test('an exact match comes first and offers no create row', () => {
  const r = rankLabels(names, 'Fin');
  assert.equal(r[0]!.name, 'Fin');
  assert.ok(!r.some((x) => x.create));
});

test('create is first only when nothing matches', () => {
  assert.deepEqual(rankLabels(names, 'Travel'), [{ name: 'Travel', create: true }]);
});

test('no fuzzy hits: letters in order are not a match', () => {
  assert.ok(!rankLabels(['Infrastructure'], 'fin').some((x) => x.name === 'Infrastructure'));
});

test('empty query lists all labels, no create row', () => {
  assert.deepEqual(rankLabels(['B', 'A'], '  ').map((x) => x.name), ['B', 'A']);
});
