import { test } from 'node:test';
import assert from 'node:assert/strict';
import { addMonths, fromHash, isDay, periodDays, startOfWeek, step, title, toHash, weekNumber } from './dates-core.ts';

test('ISO week numbers turn at the year border', () => {
  assert.equal(weekNumber('2026-12-14'), 51);
  assert.equal(weekNumber('2026-12-28'), 53); // 2026 has 53 ISO weeks
  assert.equal(weekNumber('2027-01-03'), 53);
  assert.equal(weekNumber('2027-01-04'), 1);
  assert.equal(weekNumber('2021-01-01'), 53); // belongs to 2020
  assert.equal(weekNumber('2024-12-30'), 1); // belongs to 2025
});

test('Sunday-start weeks: the week holding 1 January is week 1', () => {
  assert.equal(weekNumber('2026-12-27', 0), 1); // Sun 27 Dec .. Sat 2 Jan 2027
  assert.equal(weekNumber('2026-01-01', 0), 1);
  assert.equal(weekNumber('2026-01-04', 0), 2);
});

test('week start Monday / Sunday', () => {
  assert.equal(startOfWeek('2026-12-08'), '2026-12-07');
  assert.equal(startOfWeek('2026-12-08', 0), '2026-12-06');
  assert.equal(startOfWeek('2026-12-06'), '2026-11-30');
  assert.equal(startOfWeek('2026-12-06', 0), '2026-12-06');
  assert.deepEqual(periodDays('week', '2026-12-08', 0).slice(0, 2), ['2026-12-06', '2026-12-07']);
});

test('month grid has 5 or 6 rows', () => {
  assert.equal(periodDays('month', '2026-12-08').length, 35); // Mon 30 Nov .. Sun 3 Jan
  assert.equal(periodDays('month', '2026-12-08')[0], '2026-11-30');
  assert.equal(periodDays('month', '2026-08-01').length, 42); // Aug 2026 starts on Saturday
  assert.equal(periodDays('month', '2021-02-01').length, 28); // Feb 2021: Monday 1st, 28 days
});

test('steps and month clamping', () => {
  assert.equal(step('week', '2026-12-08', 1), '2026-12-15');
  assert.equal(step('day', '2026-12-31', 1), '2027-01-01');
  assert.equal(step('3day', '2026-12-08', -1), '2026-12-05');
  assert.equal(step('month', '2026-12-08', 1), '2027-01-08');
  assert.equal(addMonths('2027-01-31', 1), '2027-02-28');
  assert.equal(addMonths('2028-03-31', -1), '2028-02-29');
});

test('titles', () => {
  assert.equal(title('month', '2026-12-08'), 'December 2026');
  assert.equal(title('week', '2026-12-15'), 'Week 51 · 14–20 Dec');
  assert.equal(title('week', '2026-12-30'), 'Week 53 · 28 Dec – 3 Jan');
  assert.equal(title('day', '2026-12-08'), 'Tuesday, 8 Dec 2026');
});

test('hash round trip', () => {
  const s = { v: 'week', d: '2026-12-15' } as const;
  assert.equal(toHash(s), '#calendar?v=week&d=2026-12-15');
  assert.deepEqual(fromHash(toHash(s)), s);
  assert.deepEqual(fromHash('#calendar?v=month&d=2026-02-01'), { v: 'month', d: '2026-02-01' });
  assert.deepEqual(fromHash('#calendar'), { v: null, d: null });
  assert.deepEqual(fromHash('#calendar?v=year&d=2026-02-30'), { v: null, d: null });
  assert.equal(fromHash('#feed'), null);
  assert.equal(isDay('2026-02-29'), false);
  assert.equal(isDay('2028-02-29'), true);
});
