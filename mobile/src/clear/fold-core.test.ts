import { test } from 'node:test';
import assert from 'node:assert/strict';
import { excerpt, foldPlan, names } from './fold-core.ts';

const m = (id: string, read = true) => ({ id, read });

test('newest open, older read ones fold, a long run gathers into a stack', () => {
  const msgs = ['1', '2', '3', '4', '5', '6'].map((id) => m(id));
  assert.deepEqual(foldPlan(msgs), [
    { kind: 'stack', key: '1', ids: ['1', '2', '3', '4'] },
    { kind: 'fold', id: '5' },
    { kind: 'open', id: '6' },
  ]);
});

test('short runs stay lines; unread and opened messages open', () => {
  const msgs = [m('1'), m('2', false), m('3'), m('4'), m('5')];
  assert.deepEqual(foldPlan(msgs, new Set(['4'])), [
    { kind: 'fold', id: '1' }, { kind: 'open', id: '2' }, { kind: 'fold', id: '3' },
    { kind: 'open', id: '4' }, { kind: 'open', id: '5' },
  ]);
});

test('an expanded stack shows every line', () => {
  const msgs = ['a', 'b', 'c', 'd', 'e'].map((id) => m(id));
  assert.deepEqual(foldPlan(msgs, new Set(), new Set(['a'])).map((s) => s.kind), ['fold', 'fold', 'fold', 'fold', 'open']);
  assert.deepEqual(foldPlan([m('x')]), [{ kind: 'open', id: 'x' }]);
});

test('excerpt skips quotes and stops at the signature', () => {
  assert.equal(excerpt('\nOn Tue, Ana wrote:\n> old\nThanks,   see below.\nBest\n-- \nAna'), 'Thanks, see below. Best');
  assert.equal(excerpt('word '.repeat(60), 20).length, 20);
  assert.ok(excerpt('word '.repeat(60), 20).endsWith('…'));
});

test('names keeps order, counts the rest', () => {
  assert.deepEqual(names(['Ana', 'You', 'Ana', 'Bo', 'Cy']), { shown: ['Ana', 'You', 'Bo'], more: 1 });
});
