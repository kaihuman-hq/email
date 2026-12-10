import { test } from 'node:test';
import assert from 'node:assert/strict';

import { tlDay } from './project-tl.ts';
test('timeline day: time today, Yesterday, weekday this week, date this year, else with year', () => {
  const now = new Date(2026, 11, 10, 15, 0); // Thu Dec 10 2026, local
  const ts = (d: Date) => Math.floor(d.getTime() / 1000);
  assert.match(tlDay(ts(new Date(2026, 11, 10, 9, 5)), now), /9:05|09:05/);
  assert.equal(tlDay(ts(new Date(2026, 11, 9, 23, 0)), now), 'Yesterday');
  assert.equal(tlDay(ts(new Date(2026, 11, 7, 8, 0)), now), new Date(2026, 11, 7).toLocaleDateString(undefined, { weekday: 'short' }));
  assert.equal(tlDay(ts(new Date(2026, 1, 3, 8, 0)), now), new Date(2026, 1, 3).toLocaleDateString(undefined, { month: 'short', day: 'numeric' }));
  assert.match(tlDay(ts(new Date(2024, 2, 2, 8, 0)), now), /2024/);
});
