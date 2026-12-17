import { test } from 'node:test';
import assert from 'node:assert/strict';
import { otherTab, pickTab } from './overview-tab-core.ts';

const K = ['feed', 'paper-trail'];

test('pickTab keeps a remembered tab the card has', () => {
  assert.equal(pickTab(K, 'paper-trail'), 'paper-trail');
  assert.equal(pickTab(K, null), 'feed');
  assert.equal(pickTab(K, 'gone'), 'feed');
  assert.equal(pickTab([], 'feed'), '');
});

test('otherTab steps to the next tab and wraps', () => {
  assert.equal(otherTab(K, 'feed'), 'paper-trail');
  assert.equal(otherTab(K, 'paper-trail'), 'feed');
});
