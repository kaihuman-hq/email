import { test } from 'node:test';
import assert from 'node:assert/strict';
import { buildQueue, share, leftLabel, ending } from './queue-core.ts';
import type { Sender, Thread, Stack } from '../api/types.ts';

const tile = { text: 'A', ring: 'lo' as const };
const sender = (addr: string, ids: string[]): Sender => ({ addr, name: addr, domain: 'x', n: ids.length, subjects: [], tile, thread_ids: ids });
const thread = (id: string): Thread => ({
  t: 'thread', id, subject: id, snippet: '', at: 0, unread: true, n: 1, container: 'needs-answer',
  from: { name: 'a', addr: 'a@x', mine: false }, att: false, needs: false, labels: [],
  state: { todo: false, aside: false, muted: false },
});
const stack = (key: string): Stack => ({ t: 'stack', key, title: key, kind: 'k', n: 2, unread: 0, at: 0, newest: thread('s') });

test('order: Screener, then needs-you, then Needs answer; each thread once', () => {
  const q = buildQueue(
    [sender('new@x', ['9'])],
    { sections: [{ key: 'todo', title: '', total: 1, items: [thread('7')] }, { key: 'needs-you', title: '', total: 2, items: [thread('2'), thread('1')] }] },
    [thread('1'), stack('k'), thread('3'), thread('9')],
  );
  assert.deepEqual(q.map((e) => e.key), ['s:new@x', 't:2', 't:1', 't:3']);
});

test('skip keeps handled entries out on a rebuild', () => {
  const q = buildQueue([sender('a@x', [])], { sections: [] }, [thread('1'), thread('2')], new Set(['s:a@x', 't:1']));
  assert.deepEqual(q.map((e) => e.key), ['t:2']);
});

test('ring, label, ending', () => {
  assert.equal(share(0, 0), 0);
  assert.equal(share(3, 1), 0.75);
  assert.equal(leftLabel(5), '5 left');
  assert.equal(leftLabel(1), 'Last one');
  assert.equal(ending(2, 2, false), 'continue');
  assert.equal(ending(0, 0, false), 'zero');
  assert.equal(ending(0, 0, true), 'pill');
  assert.equal(ending(0, 4, false), 'pill');
});

test('shown ring: a start mark, then the real share', async () => {
  const { shown, START_MARK } = await import('./queue-core.ts');
  assert.equal(shown(0, 0), 0);
  assert.equal(shown(0, 36), START_MARK);
  assert.equal(shown(18, 18), 0.5);
  assert.equal(shown(5, 0), 1);
});
