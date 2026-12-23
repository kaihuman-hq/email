import { test } from 'node:test';
import assert from 'node:assert/strict';
import { TABS, searchHref } from './dock-core.ts';

test('tab bar: Today, Mail, Projects, Calendar with their roots', () => {
  assert.deepEqual(TABS.map((t) => [t.tab, t.href, t.label]), [
    ['today', '/today', 'Today'], ['mail', '/list', 'Mail'], ['projects', '/projects', 'Projects'], ['calendar', '/calendar', 'Calendar'],
  ]);
  assert.equal(new Set(TABS.map((t) => t.icon)).size, TABS.length);
});

test('search query: blank stays, text opens search with the query', () => {
  assert.equal(searchHref(''), undefined);
  assert.equal(searchHref('   '), undefined);
  assert.equal(searchHref('from:maya'), '/search?q=from%3Amaya');
  assert.equal(searchHref('a b'), '/search?q=a%20b');
});
