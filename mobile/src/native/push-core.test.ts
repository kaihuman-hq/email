import { test } from 'node:test';
import assert from 'node:assert/strict';
import { apnsEnv, badgeFrom, badgeValue, routeFromData, routeFromUrl } from './push-core.ts';

test('route from payload', () => {
  assert.equal(routeFromData({ thrid: '1844' }), '/thread/1844');
  assert.equal(routeFromData({ thrid: 77 }), '/thread/77');
  assert.equal(routeFromData({ thread: 'a-b_c' }), '/thread/a-b_c');
  for (const d of [null, undefined, 'x', {}, { thrid: '../x' }, { thrid: '' }, { thrid: {} }]) assert.equal(routeFromData(d), null);
});
test('route from url', () => {
  assert.equal(routeFromUrl('kmail://thread/12'), '/thread/12');
  assert.equal(routeFromUrl('/thread/12?x=1'), '/thread/12');
  assert.equal(routeFromUrl('kmail://settings'), null);
  assert.equal(routeFromUrl('kmail://thread/%E0'), null);
  assert.equal(routeFromUrl('kmail://thread/%2E%2E%2Fx'), null);
});
test('badge', () => {
  assert.equal(badgeValue(7), 7);
  assert.equal(badgeValue('3'), 3);
  assert.equal(badgeValue(-1), 0);
  assert.equal(badgeValue(undefined), 0);
  assert.equal(badgeValue(NaN), 0);
  assert.equal(badgeValue(2.9), 2);
});
test('apns env', () => {
  assert.equal(apnsEnv(true), 'sandbox');
  assert.equal(apnsEnv(false), 'production');
});
test('badge counts Screener + Needs answer, like the server push', () => {
  const counts = { screener: { total: 3, unread: 1 }, 'needs-answer': { total: 4, unread: 0 }, feed: { total: 9, unread: 9 } };
  assert.equal(badgeFrom({ open: 12, counts }), 7);
  assert.equal(badgeFrom({ open: 5, counts: {} }), 0);
  assert.equal(badgeFrom({ open: 5 }), 5);
  assert.equal(badgeFrom(undefined), undefined);
});

test('Sweep nudge and kmail://sweep open the Sweep', () => {
  assert.equal(routeFromData({ sweep: true }), '/sweep');
  assert.equal(routeFromData({ route: 'sweep' }), '/sweep');
  assert.equal(routeFromUrl('kmail://sweep'), '/sweep');
  assert.equal(routeFromUrl('/sweep'), '/sweep');
  assert.equal(routeFromUrl('kmail://sweeps'), null);
});
