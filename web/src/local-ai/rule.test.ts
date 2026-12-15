import { test } from 'node:test';
import assert from 'node:assert/strict';
import { compact, normalize, ruleRequest, type RuleDraft } from './rule.ts';

const one = (c: unknown[], a: unknown[] = ['archive'], labels: string[] = []) => normalize({ n: 'x', m: 'all', c: [c], a }, labels);
const cond0 = (c: unknown[]) => one(c)?.conditions.conditions[0];

test('every op, negate and valueless', () => {
  for (const op of ['contains', 'equals', 'regex', 'starts_with', 'ends_with', 'not_contains'])
    assert.deepEqual(cond0(['from', op, 'a.b']), { field: 'from', op, value: 'a.b' });
  assert.deepEqual(cond0(['subject', '!equals', 'hi']), { field: 'subject', op: 'equals', value: 'hi', negate: true });
  assert.deepEqual(cond0(['subject', 'is_empty']), { field: 'subject', op: 'is_empty', value: '' });
  assert.deepEqual(cond0(['to', '!not_empty', 'ignored']), { field: 'to', op: 'not_empty', value: '', negate: true });
  assert.deepEqual(cond0(['to', 'bogus', 'v']), { field: 'to', op: 'contains', value: 'v' });
  assert.equal(one(['to', 'contains', ' ']), null);
  assert.equal(one(['to', 'contains']), null);
  assert.equal(one(['to', 'regex', '(']), null);
  assert.deepEqual(cond0(['to', 'regex', '^a+$']), { field: 'to', op: 'regex', value: '^a+$' });
});

test('field tokens', () => {
  assert.equal(cond0(['list', 'equals', 'x'])?.field, 'list_id');
  assert.equal(cond0(['stack', 'equals', 'x'])?.field, 'group_key');
  assert.equal(cond0(['label', 'equals', 'x'])?.field, 'has_label');
  assert.deepEqual(cond0(['header:X-Foo', 'contains', 'x']), { field: 'header', op: 'contains', value: 'x', header: 'X-Foo' });
  assert.equal(one(['header:Bad Name', 'contains', 'x']), null);
  assert.equal(one(['header:', 'contains', 'x']), null);
  assert.equal(one(['nope', 'contains', 'x']), null);
});

test('domain', () => {
  const want = { field: 'from', op: 'ends_with', value: '@news.com' };
  assert.deepEqual(cond0(['domain', 'equals', 'news.com']), want);
  assert.deepEqual(cond0(['domain', 'equals', '@news.com']), want);
  assert.deepEqual(cond0(['domain', '!equals', 'news.com']), { ...want, negate: true });
  assert.deepEqual(cond0(['domain', 'contains', 'news.com']), want);
  assert.equal(one(['domain', 'equals', '@']), null);
});

test('actions', () => {
  const r = normalize({ c: [['from', 'contains', 'a']], a: ['label:Bills', 'unlabel:Old', 'archive', 'read', 'move:feed', 'needs', '!needs', 'dev', 'move:nowhere', 'bogus', 'archive', 'label:'] });
  assert.deepEqual(r?.actions, [
    { type: 'add_label', label: 'Bills' }, { type: 'remove_label', label: 'Old' }, { type: 'archive' }, { type: 'mark_read' },
    { type: 'move', container: 'feed' }, { type: 'set_needs_action', value: true }, { type: 'set_needs_action', value: false }, { type: 'move_to_dev' },
  ]);
  assert.equal(one(['from', 'contains', 'a'], ['move:nowhere']), null);
});

test('old object format', () => {
  const r = normalize({
    name: 'Old', match: 'any',
    conditions: [{ field: 'header', header: 'List-Id', op: 'equals', value: 'x', negate: true }, { field: 'from', op: 'contains', value: 'a' }],
    actions: [{ type: 'add_label', label: 'L' }, { type: 'move', container: 'done' }, { type: 'set_needs_action', value: false }],
  });
  assert.equal(r?.name, 'Old');
  assert.equal(r?.conditions.match, 'any');
  assert.deepEqual(r?.conditions.conditions[0], { field: 'header', op: 'equals', value: 'x', header: 'List-Id', negate: true });
  assert.equal(r?.actions.length, 3);
  const nested = normalize({ conditions: { match: 'any', conditions: [{ field: 'to', value: 'q' }] }, actions: [{ type: 'archive' }] });
  assert.equal(nested?.conditions.match, 'any');
});

test('labels: exact, closest, new', () => {
  const L = ['Receipts', 'Work'];
  const lab = (s: string) => one(['from', 'contains', 'a'], [`label:${s}`], L)?.actions[0]?.label;
  assert.equal(lab('receipts'), 'Receipts');
  assert.equal(lab('Receipt'), 'Receipts');
  assert.equal(lab('re-ceipts'), 'Receipts');
  assert.equal(lab('  Travel '), 'Travel');
  assert.equal(lab('x'.repeat(80))?.length, 60);
});

test('null when nothing survives; default name; match', () => {
  assert.equal(normalize(null), null);
  assert.equal(normalize({ c: [], a: ['archive'] }), null);
  assert.equal(normalize({ c: [['from', 'contains', 'a']], a: [] }), null);
  const r = normalize({ m: 'any', c: [['from', 'contains', 'a']], a: ['archive'] });
  assert.equal(r?.name, 'from a');
  assert.equal(r?.conditions.match, 'any');
});

test('relevant labels only, cap 8, none = no line', () => {
  const L = ['Receipts', 'Work stuff', 'Travel'];
  assert.equal(ruleRequest('label receipts mail', L).prompt, 'Labels: Receipts\nText: label receipts mail');
  assert.match(ruleRequest('put in work', L).prompt, /^Labels: Work stuff\n/);
  assert.match(ruleRequest('tra mail', L).prompt, /^Labels: Travel\n/);
  assert.equal(ruleRequest('archive spam', L).prompt, 'Text: archive spam');
  const many = Array.from({ length: 12 }, (_, i) => `box${i}`);
  assert.equal(ruleRequest('box', many).prompt.split('\n')[0]!.split(', ').length, 8);
});

test('refine prompt carries the compact rule', () => {
  const prev: RuleDraft = {
    name: 'News', enabled: true,
    conditions: { match: 'all', conditions: [
      { field: 'from', op: 'ends_with', value: '@news.com' },
      { field: 'list_id', op: 'is_empty', value: '', negate: true },
      { field: 'header', op: 'contains', value: 'x', header: 'X-Foo' },
    ] },
    actions: [{ type: 'archive' }, { type: 'add_label', label: 'N' }, { type: 'set_needs_action', value: false }],
  };
  const c = compact(prev);
  assert.deepEqual(c.c, [['domain', 'equals', 'news.com'], ['list', '!is_empty'], ['header:X-Foo', 'contains', 'x']]);
  assert.deepEqual(c.a, ['archive', 'label:N', '!needs']);
  assert.deepEqual(normalize(c), prev);
  const p = ruleRequest('also mark read', [], prev).prompt;
  assert.ok(p.includes(`Rule: ${JSON.stringify(c)}\nChange: also mark read`));
});

test('token budget', () => {
  const r = ruleRequest('archive mail from @news.com', []);
  const total = r.system.length + r.prompt.length + JSON.stringify(r.schema).length;
  console.log('system', r.system.length, 'total', total);
  assert.ok(r.system.length <= 520, `system ${r.system.length}`);
  assert.ok(total <= 900, `total ${total}`);
});

test('delete actions: compact tokens and object format', () => {
  const c = [['from', 'contains', 'x']];
  const d = (a: unknown[]) => normalize({ n: 'r', m: 'all', c, a }, [])?.actions;
  assert.deepEqual(d(['delete']), [{ type: 'delete' }]);
  assert.deepEqual(d(['archive', 'delete:30']), [{ type: 'archive' }, { type: 'delete_after', days: 30 }]);
  assert.deepEqual(d([{ type: 'delete_after', days: 14 }]), [{ type: 'delete_after', days: 14 }]);
  assert.equal(d(['delete:0']), undefined);
  assert.equal(d(['delete:9999']), undefined);
  assert.equal(d(['delete:abc']), undefined);
  const draft = normalize({ n: 'r', m: 'all', c, a: ['delete', 'delete:30'] }, [])!;
  assert.deepEqual(compact(draft).a, ['delete', 'delete:30']);
});
