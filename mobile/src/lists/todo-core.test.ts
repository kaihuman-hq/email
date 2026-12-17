import { test } from 'node:test';
import assert from 'node:assert/strict';
import { TODO_CAP, todoSection } from './todo-core.ts';
import type { Item, Thread } from '../api/types.ts';

const t = (id: string, todo = true): Thread => ({
  t: 'thread', id, at: 1, container: 'done', subject: id, snippet: '', from: { name: 'A', addr: 'a@x' },
  n: 1, unread: false, att: false, needs: false, labels: [], state: { todo, aside: false, muted: false },
}) as unknown as Thread;

test('hidden when empty, in the To do view itself and before the list loads', () => {
  assert.equal(todoSection('needs-answer', [], 0), null);
  assert.equal(todoSection('todos', [t('1')], 1), null);
  assert.equal(todoSection('needs-answer', undefined, undefined), null);
});

test('caps the rows, counts the rest and keeps only real to-do threads', () => {
  const items: Item[] = [t('1'), t('2'), t('3'), t('4'), t('5', false)];
  const s = todoSection('feed', items, 9)!;
  assert.deepEqual(s.rows.map((r) => r.id), ['1', '2', '3'].slice(0, TODO_CAP));
  assert.equal(s.count, 9);
  assert.equal(s.more, 9 - TODO_CAP);
  assert.equal(s.title, 'To do');
});

test('count falls back to the loaded rows; collapsed shows no rows', () => {
  const s = todoSection('needs-answer', [t('1'), t('2')], undefined)!;
  assert.equal(s.count, 2);
  assert.equal(s.more, 0);
  assert.deepEqual(todoSection('needs-answer', [t('1')], 1, true)!.rows, []);
});

test('stacks are skipped (a to-do is a thread)', () => {
  const stack = { t: 'stack', key: 'k', n: 2, unread: 0, at: 1, title: 'x', newest: t('9') } as unknown as Item;
  assert.deepEqual(todoSection('needs-answer', [stack, t('1')], 2)!.rows.map((r) => r.id), ['1']);
});
