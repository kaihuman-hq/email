import { test } from 'node:test';
import assert from 'node:assert/strict';
import { keepLazy } from './morph-core.ts';

const el = (attrs: Record<string, string>, kids = 0) => ({
  nodeType: 1, getAttribute: (n: string) => attrs[n] ?? null, firstChild: kids ? {} : null,
}) as unknown as Element;
const lazy = { 'hx-get': '/view/project?p=A', 'hx-trigger': 'load' };

test('a filled lazy part stays when the server sends it empty (prod: Projects rows vanished)', () => {
  assert.ok(keepLazy(el(lazy, 9), el(lazy, 0)));
});
test('other nodes morph as usual', () => {
  assert.ok(!keepLazy(el(lazy, 0), el(lazy, 0)), 'nothing shown yet');
  assert.ok(!keepLazy(el(lazy, 9), el({ ...lazy, 'hx-get': '/view/project?p=B' }, 0)), 'another project');
  assert.ok(!keepLazy(el({ 'hx-get': '/x' }, 3), el({ 'hx-get': '/x' }, 0)), 'not lazy');
  assert.ok(!keepLazy(el(lazy, 9), el(lazy, 2)), 'server sent content');
  assert.ok(!keepLazy({ nodeType: 3 } as unknown as Element, el(lazy)), 'text node');
});
