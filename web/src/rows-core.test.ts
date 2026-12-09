import { test } from 'node:test';
import assert from 'node:assert/strict';
import { rowShown, type El } from './rows-core.ts';

// Tiny fake tree: each node has classes and a parent; `closest` matches the selectors rows-core uses.
type N = El & { cls: string[]; parent: N | null; tag: string };
const node = (tag: string, cls: string[], parent: N | null): N => {
  const n: N = {
    tag, cls, parent,
    classList: { contains: (c: string) => cls.includes(c) },
    closest(sel: string): N | null {
      for (let x: N | null = n; x; x = x.parent) if (match(x, sel)) return x;
      return null;
    },
  };
  return n;
};
const match = (x: N, sel: string): boolean => {
  if (sel === '.leaving') return x.cls.includes('leaving');
  if (sel === '.stack-items > li') return x.tag === 'li' && !!x.parent?.cls.includes('stack-items');
  if (sel === 'li.stack') return x.tag === 'li' && x.cls.includes('stack');
  throw new Error(`unexpected selector ${sel}`);
};
const stack = (open: boolean, needs = false) => {
  const s = node('li', open ? ['stack', 'open'] : ['stack'], node('ul', [], null));
  const head = node('div', ['thread-row', 'stack-head'], s);
  const items = node('ul', ['stack-items'], s);
  const li = node('li', needs ? ['needs'] : [], items);
  return { head, member: node('div', ['thread-row'], li) };
};

test('plain row is shown', () => {
  assert.equal(rowShown(node('div', ['thread-row'], node('li', [], null))), true);
});
test('row inside a leaving li is not', () => {
  assert.equal(rowShown(node('div', ['thread-row'], node('li', ['leaving'], null))), false);
});
test('stack head always shown, collapsed member hidden', () => {
  const s = stack(false);
  assert.equal(rowShown(s.head), true);
  assert.equal(rowShown(s.member), false);
});
test('open stack shows members', () => {
  assert.equal(rowShown(stack(true).member), true);
});
test('needs-you member shows in a collapsed stack', () => {
  assert.equal(rowShown(stack(false, true).member), true);
});
