import { test } from 'node:test';
import assert from 'node:assert/strict';
import { celebrate, localDay, type Tick } from './zero-core.ts';

const t = (o: Partial<Tick> = {}): Tick => ({ on: true, open: 0, zero: true, first_today: true, streak: 1, best: 1, peak: 14, ...o });

test('local day pads', () => {
  assert.equal(localDay(new Date(2026, 0, 5, 23, 59)), '2026-01-05');
  assert.equal(localDay(new Date(2026, 11, 31, 0, 0)), '2026-12-31');
});

test('celebrate once per day, only on first zero', () => {
  assert.equal(celebrate(t(), null, '2026-12-07'), 'From 14 to zero');
  assert.equal(celebrate(t({ streak: 6 }), '2026-12-06', '2026-12-07'), 'From 14 to zero · day 6');
  assert.equal(celebrate(t({ peak: 0 }), null, '2026-12-07'), 'Inbox zero');
  assert.equal(celebrate(t(), '2026-12-07', '2026-12-07'), null);
  assert.equal(celebrate(t({ first_today: false }), null, '2026-12-07'), null);
  assert.equal(celebrate(t({ zero: false }), null, '2026-12-07'), null);
  assert.equal(celebrate(t({ on: false }), null, '2026-12-07'), null);
});
