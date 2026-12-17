import assert from 'node:assert/strict';
import { test } from 'node:test';
import { ackValue, canSend, waitText } from './agent-draft-core.ts';

const t = (addr: string, checked: boolean) => ({ addr, checked });

test('no first contacts: send allowed', () => {
  assert.ok(canSend([]));
  assert.equal(ackValue([]), '');
  assert.equal(waitText([]), '');
});
test('every tick is needed', () => {
  assert.ok(!canSend([t('a@x', true), t('b@x', false)]));
  assert.ok(canSend([t('a@x', true), t('b@x', true)]));
});
test('ack lists only ticked addresses', () => {
  assert.equal(ackValue([t('a@x', true), t('b@x', false), t('c@x', true)]), 'a@x,c@x');
});
test('wait text', () => {
  assert.equal(waitText([t('a@x', false)]), 'Tick the first-contact recipient to send');
  assert.equal(waitText([t('a@x', false), t('b@x', false)]), 'Tick 2 first-contact recipients to send');
});
