import { test } from 'node:test';
import assert from 'node:assert/strict';
import { rowTime, headline, agendaTime, untilLabel, foldDate, countLine, localDay } from './time-core.ts';

// Sat 2026-12-12 10:00 UTC; tzo -60 = UTC+1, so local 11:00.
const now = Date.UTC(2026, 11, 12, 10, 0) / 1000;
const tzo = -60;
const at = (y: number, m: number, d: number, h: number, mi = 0) => Date.UTC(y, m - 1, d, h, mi) / 1000;

test('rowTime', () => {
  assert.equal(rowTime(at(2026, 12, 12, 8, 41), now, tzo), '9:41');
  assert.equal(rowTime(at(2026, 12, 11, 12), now, tzo), 'Yesterday');
  assert.equal(rowTime(at(2026, 12, 8, 12), now, tzo), 'Tue');
  assert.equal(rowTime(at(2026, 12, 3, 12), now, tzo), 'Dec 3');
  assert.equal(rowTime(at(2025, 12, 3, 12), now, tzo), 'Dec 3, 2025');
  assert.equal(rowTime(at(2026, 12, 12, 13, 5), now, tzo), '14:05');
});

test('day boundary follows the offset', () => {
  // 23:30 UTC on the 11th is 00:30 local on the 12th
  assert.equal(rowTime(at(2026, 12, 11, 23, 30), now, tzo), '0:30');
  assert.equal(rowTime(at(2026, 12, 11, 23, 30), now, 0), 'Yesterday');
});

test('headline and localDay', () => {
  assert.deepEqual(headline(now, tzo), { weekday: 'Saturday', day: '12', month: 'December' });
  assert.equal(localDay(now, tzo), '2026-12-12');
  assert.equal(localDay(at(2026, 12, 12, 23, 30), tzo), '2026-12-13');
});

test('agendaTime', () => {
  assert.equal(agendaTime({ start: at(2026, 12, 12, 8, 30), all_day: false }, now, tzo), '9:30');
  assert.equal(agendaTime({ start: at(2026, 12, 12, 0), all_day: true }, now, tzo), 'All day');
  assert.equal(agendaTime({ start: at(2026, 12, 13, 8, 30), all_day: false }, now, tzo), 'Tomorrow 9:30');
});

test('untilLabel', () => {
  assert.equal(untilLabel(at(2026, 12, 12, 14), now, tzo), 'until 3 pm');
  assert.equal(untilLabel(at(2026, 12, 12, 8, 30), now, tzo), 'until 9:30 am');
  assert.equal(untilLabel(at(2026, 12, 14, 8), now, tzo), 'until Mon');
  assert.equal(untilLabel(at(2026, 12, 30, 8), now, tzo), 'until Dec 30');
});

test('foldDate', () => {
  assert.equal(foldDate(at(2026, 12, 12, 8, 41), now, tzo), 'Today 9:41');
  assert.equal(foldDate(at(2026, 12, 11, 12), now, tzo), 'Yesterday 13:00');
  assert.equal(foldDate(at(2026, 12, 3, 12), now, tzo), 'Dec 3, 13:00');
  assert.equal(foldDate(at(2025, 12, 3, 12), now, tzo), 'Dec 3, 2025');
});

test('countLine', () => {
  assert.equal(countLine(7, 2), '7 open · 2 need you');
  assert.equal(countLine(1, 0), '1 open');
  assert.equal(countLine(0, 0), 'Nothing open');
  assert.equal(countLine(3, 1), '3 open · 1 needs you');
});
