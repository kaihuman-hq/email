import assert from 'node:assert/strict';
import { test } from 'node:test';
import { decode, describeAct, describeCond, encode, opLabel, sentence, valueless, type UiCond } from './rule-text-core.ts';
import type { RuleCond } from '../api/types-manage.ts';

test('domain shortcut round-trips through the stored shape', () => {
  const stored = encode({ field: 'from_domain', op: 'equals', value: '@Shop.example' });
  assert.deepEqual(stored, { field: 'from', op: 'ends_with', value: '@Shop.example' });
  assert.deepEqual(decode(stored), { field: 'from_domain', op: 'equals', value: 'Shop.example' });
  const neg = encode({ field: 'from_domain', op: 'equals', value: 'x.org', negate: true });
  assert.equal(neg.negate, true);
  assert.equal(decode(neg).negate, true);
  const plain: RuleCond = { field: 'from', op: 'ends_with', value: 'corp' };
  assert.deepEqual(decode(plain), plain);
  assert.deepEqual(encode(plain as UiCond), plain);
});

test('every op has plain wording', () => {
  const w = (op: RuleCond['op'], negate?: boolean) => describeCond({ field: 'subject', op, value: 'x', negate });
  assert.equal(w('contains'), 'Subject contains “x”');
  assert.equal(w('contains', true), "Subject doesn't contain “x”");
  assert.equal(w('not_contains'), "Subject doesn't contain “x”");
  assert.equal(w('starts_with'), 'Subject starts with “x”');
  assert.equal(w('starts_with', true), "Subject doesn't start with “x”");
  assert.equal(w('ends_with'), 'Subject ends with “x”');
  assert.equal(w('ends_with', true), "Subject doesn't end with “x”");
  assert.equal(w('equals'), 'Subject is exactly “x”');
  assert.equal(w('equals', true), 'Subject is not “x”');
  assert.equal(w('regex'), 'Subject matches pattern (regex) “x”');
  assert.equal(w('regex', true), "Subject doesn't match pattern “x”");
});

test('valueless ops and headers', () => {
  assert.equal(describeCond({ field: 'to', op: 'is_empty', value: '' }), 'To / Cc is empty');
  assert.equal(describeCond({ field: 'to', op: 'is_empty', value: '', negate: true }), 'To / Cc is not empty');
  assert.equal(describeCond({ field: 'header', header: 'X-A', op: 'not_empty', value: '' }), 'header X-A is not empty');
  assert.ok(valueless('is_empty') && valueless('!not_empty') && !valueless('contains'));
  assert.equal(opLabel({ field: 'from_domain', op: 'equals', value: 'a', negate: true }), 'is not');
});

test('one readable sentence, all / any', () => {
  const s = sentence('all',
    [{ field: 'from_domain', op: 'equals', value: 'shop.example' }, { field: 'subject', op: 'contains', value: 'receipt' }, { field: 'subject', op: 'contains', value: '' }],
    [{ type: 'add_label', label: 'Receipts' }, { type: 'archive' }]);
  assert.equal(s, 'When From domain is “shop.example” and Subject contains “receipt”, add label “Receipts” and move it to Done.');
  assert.equal(sentence('any', [{ field: 'from', op: 'contains', value: 'a' }, { field: 'to', op: 'contains', value: 'b' }], []),
    'When From contains “a” or To / Cc contains “b”, …');
  assert.equal(sentence('all', [], []), 'Add a condition to describe the rule.');
});

test('actions read as sentences', () => {
  assert.equal(describeAct({ type: 'delete' }), 'delete it');
  assert.equal(describeAct({ type: 'delete_after', days: 30 }), 'delete it after 30 days');
  assert.equal(describeAct({ type: 'delete_after', days: 1 }), 'delete it after 1 day');
  assert.equal(describeAct({ type: 'move', container: 'paper-trail' }), 'move it to Records');
  assert.equal(describeAct({ type: 'set_needs_action', value: false }), 'clear the “needs you” flag');
  assert.equal(sentence('all', [{ field: 'from', op: 'contains', value: 'x' }], [{ type: 'archive' }, { type: 'delete_after', days: 30 }]),
    'When From contains “x”, move it to Done and delete it after 30 days.');
});
