import { test } from 'node:test';
import assert from 'node:assert/strict';
import { cacheable, lists } from './list-cache.ts';

test('today is cached under its full URL', () => {
  assert.equal(cacheable('/today?tzo=-60'), true);
  assert.equal(cacheable('/today'), true);
  assert.equal(cacheable('/overview'), true);
  assert.equal(cacheable('/search?q=x'), false);
  assert.equal(cacheable('/categories'), true);
  assert.equal(cacheable('/zen'), true);
  assert.equal(cacheable('/zen?c=feed&offset=60'), false);
  assert.equal(cacheable('/categories?offset=100'), false);
});

test('ten list views fit', () => {
  lists.clear();
  for (let i = 0; i < 11; i++) lists.put(`/containers/c${i}`, `${i}`);
  assert.equal(lists.size, 10);
  assert.equal(lists.get('/containers/c0'), undefined);
  assert.equal(lists.get('/containers/c10'), '10');
});
