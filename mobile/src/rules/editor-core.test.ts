import { test } from 'node:test';
import assert from 'node:assert/strict';
import { blank, canEdit, fromRule, isAdvanced, toInput } from './editor-core.ts';
import type { Rule } from '../api/types-manage.ts';

const rule: Rule = {
  id: '1', name: 'Shop', enabled: true, position: 0,
  conditions: { match: 'any', conditions: [{ field: 'from', op: 'ends_with', value: '@shop.example' }, { field: 'subject', op: 'regex', value: '^a' }] },
  actions: [{ type: 'add_label', label: 'Receipts' }],
};

test('fromRule decodes the domain shortcut; toInput encodes it back', () => {
  const f = fromRule(rule);
  assert.equal(f.conds[0].field, 'from_domain');
  assert.equal(f.match, 'any');
  const r = toInput(f);
  assert.ok(r.ok);
  if (r.ok) assert.deepEqual(r.input.conditions.conditions, rule.conditions.conditions);
});
test('regex is advanced: shown, not editable', () => {
  const f = fromRule(rule);
  assert.ok(isAdvanced(f.conds[1]));
  assert.equal(canEdit(f), false);
  assert.equal(canEdit(blank()), true);
});
test('validation errors in order', () => {
  const f = blank();
  assert.deepEqual(toInput(f), { ok: false, error: 'Give the rule a name' });
  f.name = ' R ';
  assert.deepEqual(toInput(f), { ok: false, error: 'Add a condition' });
  f.conds = [{ field: 'subject', op: 'contains', value: '  ' }];
  assert.deepEqual(toInput(f), { ok: false, error: 'Fill in the condition' });
  f.conds = [{ field: 'to', op: 'is_empty', value: '' }];
  assert.deepEqual(toInput(f), { ok: false, error: 'Add an action' });
  f.acts = [{ type: 'delete_after', days: 0 }];
  assert.deepEqual(toInput(f), { ok: false, error: 'Days must be 1 or more' });
  f.acts = [{ type: 'delete_after', days: 3 }];
  assert.ok(toInput(f).ok);
  f.acts = [{ type: 'add_label', label: '' }];
  assert.deepEqual(toInput(f), { ok: false, error: 'Choose a label' });
  f.acts = [{ type: 'remove_label', label: 'X' }, { type: 'archive' }];
  const r = toInput(f);
  assert.ok(r.ok && r.input.name === 'R');
});
