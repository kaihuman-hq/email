import { test } from 'node:test';
import assert from 'node:assert/strict';
import { addDays, columnSummary, parseDay, weeks } from './heat-core.ts';

test('weeks start on Monday, leading and trailing cells empty', () => {
  // 2025-11-05 is a Wednesday: two leading nulls
  const w = weeks('2025-11-05', [1, 2, 3, 4, 5, 6, 7, 8, 9], [1, 1, 1, 1, 1, 1, 1, 1, 1]);
  assert.equal(w.length, 2);
  assert.ok(w.every((c) => c.length === 7));
  assert.deepEqual(w[0].slice(0, 2), [null, null]);
  assert.deepEqual(w[0][2], { date: '2025-11-05', n: 1, level: 1 });
  assert.equal(w[1][0]?.date, '2025-11-10');
  assert.equal(w[1][6], null);
});
test('371 days make 53 or 54 columns', () => {
  const w = weeks('2024-12-09', Array(371).fill(1), Array(371).fill(1));
  assert.equal(w.length, 53);
  assert.equal(w[0][0]?.date, '2024-12-09');
});
test('summary: total and busiest day', () => {
  const [col] = weeks('2025-11-03', [0, 5, 20, 7, 0, 3, 7], [0, 1, 3, 1, 0, 1, 1]);
  assert.equal(columnSummary(col), 'Week of 3 Nov: 42 emails, busiest Wed 5');
});
test('summary: partial week uses its Monday; singular; none', () => {
  const [a] = weeks('2025-11-05', [1, 0, 0], [1, 0, 0]);
  assert.equal(columnSummary(a), 'Week of 3 Nov: 1 email, busiest Wed 5');
  const [b] = weeks('2025-11-03', [0, 0, 0, 0, 0, 0, 0], [0, 0, 0, 0, 0, 0, 0]);
  assert.equal(columnSummary(b), 'Week of 3 Nov: no emails');
});
test('date math is UTC across month and year ends', () => {
  assert.equal(addDays('2025-12-31', 1), '2026-01-01');
  assert.equal(addDays('2025-03-01', -1), '2025-02-28');
  assert.equal(parseDay('1970-01-02'), 86400_000);
  assert.throws(() => parseDay('x'));
});
