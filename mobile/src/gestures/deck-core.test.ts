import { test } from 'node:test';
import assert from 'node:assert/strict';
import { depthPose, hueOf, preview, tint, washStep } from './deck-core.ts';

test('hue is stable and in range', () => {
  assert.equal(hueOf('nora@studio-north.example'), hueOf('nora@studio-north.example'));
  for (const a of ['a', 'b@c.d', '', 'x'.repeat(200)]) { const h = hueOf(a); assert.ok(h >= 0 && h < 360); }
  assert.notEqual(hueOf('a@x'), hueOf('b@x'));
});

test('tint and wash', () => {
  assert.match(tint(20, false).wash, /^hsl\(20, /);
  assert.equal(washStep(0, 10), 1);
  assert.equal(washStep(9, 10), 0);
  assert.ok(washStep(3, 10) > washStep(4, 10));
  assert.equal(washStep(0, 1), 1);
});

test('depth pose', () => {
  assert.deepEqual(depthPose(0), { scale: 1, lift: 0 });
  assert.ok(depthPose(2).scale < depthPose(1).scale);
  assert.deepEqual(depthPose(9), depthPose(3));
});

test('preview drops quotes and the signature, keeps one blank line', () => {
  assert.equal(preview('Hi Sam,\n\n\nShort note.\n> quoted\n-- \nNora'), 'Hi Sam,\n\nShort note.');
  const long = preview('word '.repeat(200), 50);
  assert.ok(long.length <= 50 && long.endsWith('…'));
});

test('F5: right swipe follows the suggested destination', async () => {
  const { allowTarget, allowHint } = await import('./deck-core.ts');
  assert.equal(allowTarget(undefined), 'allow');
  assert.equal(allowTarget('feed'), 'feed');
  assert.equal(allowTarget('paper-trail'), 'records');
  assert.equal(allowTarget('done'), 'done');
  assert.equal(allowHint(undefined), 'Let in  →');
  assert.equal(allowHint('paper-trail'), 'Records  →');
});
