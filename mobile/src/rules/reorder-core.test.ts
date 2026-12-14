import { test } from 'node:test';
import assert from 'node:assert/strict';
import { a11yActions, move, sortRules } from './reorder-core.ts';
import type { Rule } from '../api/types-manage.ts';

const r = (id: string, position: number): Rule => ({ id, name: id, enabled: true, position, conditions: { match: 'all', conditions: [] }, actions: [] });
const rules = [r('c', 2), r('a', 0), r('b', 1)];

test('sortRules by position', () => assert.deepEqual(sortRules(rules).map((x) => x.id), ['a', 'b', 'c']));
test('move down and up renumbers', () => {
  const d = move(rules, 'a', 1)!;
  assert.deepEqual(d.rules.map((x) => [x.id, x.position]), [['b', 0], ['a', 1], ['c', 2]]);
  assert.equal(d.position, 2); // 1-based rank for rules.state (server smart_rules::move_to)
  const u = move(rules, 'c', -1)!;
  assert.deepEqual(u.rules.map((x) => x.id), ['a', 'c', 'b']);
  assert.equal(u.position, 2);
});
test('edges and unknown ids give null', () => {
  assert.equal(move(rules, 'a', -1), null);
  assert.equal(move(rules, 'c', 1), null);
  assert.equal(move(rules, 'zz', 1), null);
});
test('a11y actions by index', () => {
  assert.deepEqual(a11yActions(0, 3).map((a) => a.name), ['moveDown']);
  assert.deepEqual(a11yActions(1, 3).map((a) => a.label), ['Move up', 'Move down']);
  assert.deepEqual(a11yActions(2, 3).map((a) => a.name), ['moveUp']);
  assert.deepEqual(a11yActions(0, 1), []);
});
