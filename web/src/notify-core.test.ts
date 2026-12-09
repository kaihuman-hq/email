import { test } from 'node:test';
import assert from 'node:assert/strict';
import { bellState, collapse, diagnose, prefOn, pushTestLine, shouldAlert, type NotifyInfo } from './notify-core.ts';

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

test('fix3: push test line names each push service and its HTTP status', () => {
  assert.equal(pushTestLine(null), 'push test: no answer');
  assert.equal(pushTestLine({ enabled: false, devices: [] }), 'push test: push is off on the server');
  assert.equal(pushTestLine({ enabled: true, devices: [] }), 'push test: no device subscribed');
  assert.equal(pushTestLine({ enabled: true, devices: [], errors: ['no key'] }), 'push test: no key');
  assert.equal(
    pushTestLine({ enabled: true, devices: [{ service: 'fcm.googleapis.com', status: 201, ok: true }, { service: 'web.push.apple.com', status: 403, ok: false, error: 'push service answered 403 Forbidden' }] }),
    'push test: fcm.googleapis.com 201 ok · web.push.apple.com 403 failed',
  );
  assert.equal(pushTestLine({ enabled: true, devices: [{ service: '', ok: false, error: 'push request failed: timeout' }] }), 'push test: ? no answer (push request failed: timeout)');
});
