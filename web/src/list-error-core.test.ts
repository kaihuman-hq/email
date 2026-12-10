import { test } from 'node:test';
import assert from 'node:assert/strict';
import { keepRows, sameView, viewKey } from './list-error-core.ts';

test('viewKey drops limit and tzo, sorts the rest', () => {
  assert.equal(viewKey('/projects?p=Acme&limit=180'), '/projects?p=Acme');
  assert.equal(viewKey('/today?tzo=-60'), '/today');
  assert.equal(viewKey('/search?limit=200&q=a'), '/search?q=a');
  assert.equal(viewKey('/x?a=1&limit=5&b=2'), '/x?a=1&b=2');
});
test('a refresh with limit is the same view (prod: 502 on refresh replaced the list)', () => {
  assert.ok(sameView('/containers/done?limit=200', '/containers/done'));
  assert.ok(!sameView('/containers/done', '/containers/feed'));
  assert.ok(!sameView('/projects?p=A', '/projects?p=B'));
  assert.ok(!sameView('', ''));
});
test('keepRows: refresh of the shown view or of the painted copy keeps the rows', () => {
  assert.ok(keepRows({ url: '/projects?p=A&limit=150', shown: '/projects?p=A', painted: '' }));
  assert.ok(keepRows({ url: '/containers/feed', shown: '/containers/done', painted: '/containers/feed' }));
});
test('keepRows: a view change that fails shows the error block', () => {
  assert.ok(!keepRows({ url: '/containers/feed', shown: '/containers/done', painted: '' }));
});
