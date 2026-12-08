import { test } from 'node:test';
import assert from 'node:assert/strict';
import { HtmlCache } from './thread-cache.ts';

test('a fresh entry is returned, an old one is not', () => {
  const c = new HtmlCache(8, 60_000);
  c.put('1', '<a>', 1000);
  assert.equal(c.get('1', 1000 + 59_999), '<a>');
  assert.equal(c.get('1', 1000 + 60_000), undefined);
  assert.equal(c.has('1', 1000 + 60_001), false);
});

test('size cap drops the least recently used', () => {
  const c = new HtmlCache(3, 60_000);
  c.put('1', 'a', 0); c.put('2', 'b', 0); c.put('3', 'c', 0);
  assert.equal(c.get('1', 1), 'a'); // 1 is now the newest
  c.put('4', 'd', 2);
  assert.equal(c.get('2', 3), undefined);
  assert.deepEqual(['1', '3', '4'].map((k) => c.get(k, 3)), ['a', 'c', 'd']);
  assert.equal(c.size, 3);
});

test('drop by id and clear', () => {
  const c = new HtmlCache(8, 60_000);
  c.put('1', 'a', 0); c.put('2', 'b', 0);
  c.drop('1');
  assert.equal(c.get('1', 1), undefined);
  assert.equal(c.get('2', 1), 'b');
  c.clear();
  assert.equal(c.size, 0);
});

test('no TTL (Infinity) keeps entries until evicted', () => {
  const c = new HtmlCache(2, Infinity);
  c.put('/a', 'x', 0);
  assert.equal(c.get('/a', 1e12), 'x');
});

test('threadIdOf', async () => {
  const { threadIdOf } = await import('./thread-cache.ts');
  assert.equal(threadIdOf('/threads/42/container'), '42');
  assert.equal(threadIdOf('/threads/42'), '42');
  assert.equal(threadIdOf('/threads/42?prefetch=1'), '42');
  assert.equal(threadIdOf('/groups/move'), null);
});
