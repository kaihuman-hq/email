import test from 'node:test';
import assert from 'node:assert/strict';
import { pills, pillsKey, type PillLink } from './view-pills-core.ts';

const link = (url: string, o: Partial<PillLink> = {}): PillLink => ({ url, label: url, n: '', unread: false, current: false, ...o });

test('no pills unless a container is the current list', () => {
  assert.equal(pills([link('/containers/feed'), link('/containers/done')]), null);
  assert.equal(pills([]), null);
});

test('inactive pills with unread mail get the lime dot, the current one never', () => {
  const p = pills([link('/a', { unread: true, current: true, n: '4' }), link('/b', { unread: true }), link('/c')])!;
  assert.deepEqual(p.map((x) => x.dot), [false, true, false]);
  assert.equal(p[0]!.n, '4');
});

test('key changes with count, unread and current', () => {
  const a = pills([link('/a', { current: true }), link('/b')])!;
  const b = pills([link('/a'), link('/b', { current: true })])!;
  const c = pills([link('/a', { current: true, n: '1' }), link('/b')])!;
  assert.notEqual(pillsKey(a), pillsKey(b));
  assert.notEqual(pillsKey(a), pillsKey(c));
  assert.equal(pillsKey(a), pillsKey(pills([link('/a', { current: true }), link('/b')])!));
});
