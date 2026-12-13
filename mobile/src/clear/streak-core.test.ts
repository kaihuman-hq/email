import { test } from 'node:test';
import assert from 'node:assert/strict';
import { streakDots, streakWords } from './streak-core.ts';

test('dots end today; the streak fills the tail', () => {
  const d = streakDots(3, new Date(2026, 11, 13)); // a Sunday
  assert.equal(d.length, 7);
  assert.deepEqual(d.map((x) => x.label).join(''), 'MTWTFSS');
  assert.deepEqual(d.map((x) => x.on), [false, false, false, false, true, true, true]);
  assert.ok(d[6].today && !d[5].today);
  assert.ok(streakDots(40, new Date(2026, 0, 1)).every((x) => x.on));
  assert.ok(streakDots(0, new Date(2026, 0, 1)).every((x) => !x.on));
});

test('words', () => {
  assert.equal(streakWords(1, 1), 'First day at zero');
  assert.equal(streakWords(7, 11), '7 days in a row · best 11');
  assert.equal(streakWords(9, 9), '9 days in a row · your best');
});
