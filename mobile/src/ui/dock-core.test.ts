import { test } from 'node:test';
import assert from 'node:assert/strict';
import { searchHref, toggleFor } from './dock-core.ts';

test('toggle shows where it goes: Today -> Mail, Mail -> Today', () => {
  assert.deepEqual(toggleFor('today'), { icon: 'mail', label: 'Mail', href: '/list' });
  assert.deepEqual(toggleFor('mail'), { icon: 'today', label: 'Today', href: '/today' });
});

test('on Search the toggle closes the search', () => {
  const t = toggleFor('search');
  assert.equal(t.icon, 'close');
  assert.equal(t.label, 'Close search');
  assert.equal(t.href, undefined);
});

test('dock field: blank stays, text opens search with the query', () => {
  assert.equal(searchHref(''), undefined);
  assert.equal(searchHref('   '), undefined);
  assert.equal(searchHref('from:maya'), '/search?q=from%3Amaya');
  assert.equal(searchHref('a b'), '/search?q=a%20b');
});
