import { test } from 'node:test';
import assert from 'node:assert/strict';
import { bellState, collapse, diagnose, prefOn, shouldAlert, type NotifyInfo } from './notify-core.ts';

const info = (from: string): NotifyInfo => ({ notify: true, from, subject: 's', snippet: '', badge: 1 });

test('alerts unless the tab is visible AND focused (other window focused still alerts)', () => {
  assert.equal(shouldAlert(true, true), false);
  assert.equal(shouldAlert(true, false), true);
  assert.equal(shouldAlert(false, false), true);
});

test('permission granted in site settings without ever clicking the bell counts as on', () => {
  assert.equal(prefOn(null, 'granted'), true);
  assert.equal(prefOn(null, 'default'), false);
  assert.equal(prefOn('off', 'granted'), false);
  assert.equal(prefOn('on', 'granted'), true);
  assert.equal(prefOn('on', 'denied'), false);
});

test('same thread notifies again (renotify), each carries a thread tag', () => {
  const [n] = collapse([{ thrid: '7', info: info('Ann') }]);
  assert.equal(n.thrid, '7');
  assert.equal(n.tag, 'thr-7');
  assert.equal(n.renotify, true);
});

test('bell state', () => {
  assert.equal(bellState(false, 'default', null), 'unsupported');
  assert.equal(bellState(true, 'denied', 'on'), 'blocked');
  assert.equal(bellState(true, 'granted', null), 'on');
  assert.equal(bellState(true, 'default', null), 'off');
});

test('diagnostics line', () => {
  assert.equal(
    diagnose({ permission: 'granted', live: 'connected', lastEventAt: 1000, now: 61_000, push: 'on' }),
    'Permission granted · live connected · last event 1 min ago · push on',
  );
  assert.equal(
    diagnose({ permission: 'default', live: 'reconnecting', lastEventAt: undefined, now: 5, push: 'unavailable' }),
    'Permission not asked · live reconnecting · last event never · push unavailable',
  );
});
