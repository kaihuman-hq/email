import assert from 'node:assert/strict';
import { test } from 'node:test';
import { decode, describeCond, encode, sentence, valueless } from './rule-text.ts';

test('domain shortcut round-trips through the stored shape', () => {
  const stored = encode({ field: 'from_domain', op: 'equals', value: '@Shop.example' });
  assert.deepEqual(stored, { field: 'from', op: 'ends_with', value: '@Shop.example' });
  assert.deepEqual(decode(stored), { field: 'from_domain', op: 'equals', value: 'Shop.example' });
  const neg = encode({ field: 'from_domain', op: 'equals', value: 'x.org', negate: true });
  assert.equal(neg.negate, true);
  assert.equal(decode(neg).negate, true);
  // a plain "ends with" that is not a domain stays as it is
  const plain = { field: 'from', op: 'ends_with', value: 'corp' };
  assert.deepEqual(decode(plain), plain);
});

test('plain wording', () => {
  assert.equal(describeCond({ field: 'subject', op: 'starts_with', value: 'Re' }), 'Subject starts with “Re”');
  assert.equal(describeCond({ field: 'subject', op: 'starts_with', value: 'Re', negate: true }), "Subject doesn't start with “Re”");
  assert.equal(describeCond({ field: 'to', op: 'is_empty', value: '' }), 'To / Cc is empty');
  assert.equal(describeCond({ field: 'header', header: 'X-A', op: 'not_empty', value: '' }), 'header X-A is not empty');
  assert.equal(describeCond({ field: 'subject', op: 'regex', value: '^a' }), 'Subject matches pattern (regex) “^a”');
  assert.ok(valueless('is_empty') && valueless('not_empty') && !valueless('contains'));
});

test('one readable sentence', () => {
  const s = sentence('all',
    [{ field: 'from_domain', op: 'equals', value: 'shop.example' }, { field: 'subject', op: 'contains', value: 'receipt' }, { field: 'subject', op: 'contains', value: '' }],
    [{ type: 'add_label', label: 'Receipts' }, { type: 'archive' }]);
  assert.equal(s, 'When From domain is “shop.example” and Subject contains “receipt”, add label “Receipts” and move it to Done.');
  assert.equal(sentence('any', [{ field: 'from', op: 'contains', value: 'a' }, { field: 'to', op: 'contains', value: 'b' }], []), 'When From contains “a” or To / Cc contains “b”, …');
  assert.equal(sentence('all', [], []), 'Add a condition to describe the rule.');
});

import { describeAct as _da, sentence as _sentence } from './rule-text.ts';
test('delete actions read as sentences', () => {
  assert.equal(_da({ type: 'delete' }), 'delete it');
  assert.equal(_da({ type: 'delete_after', days: 30 }), 'delete it after 30 days');
  assert.equal(_da({ type: 'delete_after', days: 1 }), 'delete it after 1 day');
  assert.equal(_sentence('all', [{ field: 'from', op: 'contains', value: 'x' }], [{ type: 'archive' }, { type: 'delete_after', days: 30 }]),
    'When From contains “x”, move it to Done and delete it after 30 days.');
});
