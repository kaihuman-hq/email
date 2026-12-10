import { test } from 'node:test';
import assert from 'node:assert/strict';
import { actionsFor, conditionsFor, initialChosen, nameFor, toggle, type Candidate } from './rule-mail-core.ts';

const c = (id: string, field: string, op: string, value: string, extra: Partial<Candidate> = {}): Candidate =>
  ({ id, label: id, checked: false, condition: { field, op, value }, ...extra });
const cands: Candidate[] = [
  c('from', 'from', 'equals', 'anna@shop.example', { checked: true }),
  c('domain', 'from', 'regex', '@shop\\.example$'),
  c('subject-is', 'subject', 'equals', 'Your receipt', { group: 'subject' }),
  c('subject-has', 'subject', 'contains', 'receipt', { group: 'subject' }),
  c('list-id', 'list_id', 'equals', '<news.shop.example>'),
];

test('starts with the server defaults', () => {
  assert.deepEqual([...initialChosen(cands)], ['from']);
});
test('toggle flips, and a group allows one choice', () => {
  let s = toggle(initialChosen(cands), 'subject-is', cands);
  assert.deepEqual([...s].sort(), ['from', 'subject-is']);
  s = toggle(s, 'subject-has', cands);
  assert.deepEqual([...s].sort(), ['from', 'subject-has']);
  s = toggle(s, 'from', cands);
  assert.deepEqual([...s], ['subject-has']);
  assert.ok(!toggle(s, 'nope', cands).has('nope'));
});
test('conditions keep candidate order and copy the condition', () => {
  const s = new Set(['list-id', 'from']);
  const out = conditionsFor(cands, s);
  assert.deepEqual(out.map((x) => x.field), ['from', 'list_id']);
  out[0]!.value = 'changed';
  assert.equal(cands[0]!.condition.value, 'anna@shop.example');
});
test('actions: label then Done, each optional', () => {
  assert.deepEqual(actionsFor(' Receipts ', true), [{ type: 'add_label', label: 'Receipts' }, { type: 'archive' }]);
  assert.deepEqual(actionsFor('', true), [{ type: 'archive' }]);
  assert.deepEqual(actionsFor('X', false), [{ type: 'add_label', label: 'X' }]);
});
test('name from first condition and the actions', () => {
  assert.equal(nameFor(cands, new Set(['from']), actionsFor('Receipts', true)), 'anna@shop.example → Receipts, Done');
  assert.equal(nameFor(cands, new Set(['domain', 'subject-has']), actionsFor('', true)), 'shop.example + 1 → Done');
  assert.equal(nameFor(cands, new Set(), []), '');
});
test('an Add label action without a label blocks Create', async () => {
  const { labelMissing } = await import('./rule-mail-core.ts');
  assert.equal(labelMissing([{ type: 'add_label', label: '' }, { type: 'archive' }]), true);
  assert.equal(labelMissing([{ type: 'add_label', label: '  ' }]), true);
  assert.equal(labelMissing([{ type: 'add_label', label: 'Builds' }, { type: 'archive' }]), false);
  assert.equal(labelMissing([{ type: 'archive' }]), false);
  assert.equal(labelMissing([{ type: 'remove_label' }]), true);
});
