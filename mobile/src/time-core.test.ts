import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  rowTime, headline, agendaTime, untilLabel, foldDate, countLine, localDay, greeting, summaryLine,
} from './time-core.ts';

// Sat 2026-12-12 10:00 UTC; tzo -60 = UTC+1, so local 11:00.
const now = Date.UTC(2026, 11, 12, 10, 0) / 1000;
const tzo = -60;
const at = (y: number, m: number, d: number, h: number, mi = 0) => Date.UTC(y, m - 1, d, h, mi) / 1000;

test('rowTime: relative under 6 h', () => {
  assert.equal(rowTime(now - 20, now, tzo), 'now');
  assert.equal(rowTime(now + 90, now, tzo), 'now'); // a clock a little ahead
  assert.equal(rowTime(now - 12 * 60, now, tzo), '12 min');
  assert.equal(rowTime(now - 59 * 60 - 59, now, tzo), '59 min');
  assert.equal(rowTime(now - 3 * 3600 - 600, now, tzo), '3 h');
  assert.equal(rowTime(now - 5 * 3600 - 3599, now, tzo), '5 h');
});

test('rowTime: clock, then days', () => {
  // 6 h or more ago, same local day: zero-padded 24 h clock
  assert.equal(rowTime(at(2026, 12, 12, 0, 57), now, tzo), '01:57');
  assert.equal(rowTime(at(2026, 12, 11, 23, 5), now, tzo), '00:05');
  assert.equal(rowTime(at(2026, 12, 11, 12), now, tzo), 'Yesterday');
  assert.equal(rowTime(at(2026, 12, 8, 12), now, tzo), 'Tue');
  assert.equal(rowTime(at(2026, 12, 3, 12), now, tzo), '3 Dec');
  assert.equal(rowTime(at(2026, 11, 12, 12), now, tzo), '12 Nov');
  assert.equal(rowTime(at(2025, 12, 3, 12), now, tzo), '3 Dec 2025');
});

test('rowTime: never looks like a duration', () => {
  const late = Date.UTC(2026, 11, 12, 22, 0) / 1000; // 23:00 local
  assert.equal(rowTime(at(2026, 12, 12, 13, 5), late, tzo), '14:05');
  assert.equal(rowTime(at(2026, 12, 11, 23, 57), late, tzo), '00:57');
});

test('day boundary follows the offset', () => {
  const late = Date.UTC(2026, 11, 12, 22, 0) / 1000;
  // 23:30 UTC on the 11th is 00:30 local on the 12th: today in UTC+1, yesterday in UTC
  assert.equal(rowTime(at(2026, 12, 11, 23, 30), late, tzo), '00:30');
  assert.equal(rowTime(at(2026, 12, 11, 23, 30), late, 0), 'Yesterday');
});

test('offset per timestamp (DST)', () => {
  // A zone that is UTC+2 in summer and UTC+1 in winter.
  const berlin = (ts: number) => (ts < at(2026, 10, 25, 1) ? -120 : -60);
  assert.equal(foldDate(at(2026, 7, 1, 10), now, berlin), '1 Jul, 12:00');
  assert.equal(foldDate(at(2026, 12, 1, 10), now, berlin), '1 Dec, 11:00');
});

test('headline and localDay', () => {
  assert.deepEqual(headline(now, tzo), { weekday: 'Saturday', day: '12', month: 'December' });
  assert.equal(localDay(now, tzo), '2026-12-12');
  assert.equal(localDay(at(2026, 12, 12, 23, 30), tzo), '2026-12-13');
});

test('agendaTime', () => {
  assert.equal(agendaTime({ start: at(2026, 12, 12, 8, 30), all_day: false }, now, tzo), '09:30');
  assert.equal(agendaTime({ start: at(2026, 12, 12, 0), all_day: true }, now, tzo), 'All day');
  assert.equal(agendaTime({ start: at(2026, 12, 13, 8, 30), all_day: false }, now, tzo), 'Tomorrow 09:30');
  assert.equal(agendaTime({ start: at(2026, 12, 15, 13), all_day: false }, now, tzo), 'Tue 14:00');
  assert.equal(agendaTime({ start: at(2026, 12, 30, 13), all_day: false }, now, tzo), '30 Dec 14:00');
});

test('untilLabel', () => {
  assert.equal(untilLabel(at(2026, 12, 12, 14), now, tzo), 'until 3 pm');
  assert.equal(untilLabel(at(2026, 12, 12, 8, 30), now, tzo), 'until 9:30 am');
  assert.equal(untilLabel(at(2026, 12, 14, 8), now, tzo), 'until Mon');
  assert.equal(untilLabel(at(2026, 12, 30, 8), now, tzo), 'until 30 Dec');
});

test('foldDate', () => {
  assert.equal(foldDate(at(2026, 12, 12, 8, 41), now, tzo), 'Today 09:41');
  assert.equal(foldDate(at(2026, 12, 11, 12), now, tzo), 'Yesterday 13:00');
  assert.equal(foldDate(at(2026, 12, 3, 12), now, tzo), '3 Dec, 13:00');
  assert.equal(foldDate(at(2025, 12, 3, 12), now, tzo), '3 Dec 2025');
});

test('countLine', () => {
  assert.equal(countLine(7, 2), '7 open · 2 need you');
  assert.equal(countLine(1, 0), '1 open');
  assert.equal(countLine(0, 0), 'Nothing open');
  assert.equal(countLine(3, 1), '3 open · 1 needs you');
});

test('greeting by local hour', () => {
  assert.equal(greeting(now, tzo), 'Good morning'); // 11:00
  assert.equal(greeting(at(2026, 12, 12, 13), tzo), 'Good afternoon'); // 14:00
  assert.equal(greeting(at(2026, 12, 12, 18), tzo), 'Good evening'); // 19:00
  assert.equal(greeting(at(2026, 12, 12, 23), tzo), 'Late night'); // 00:00
});

test('summaryLine: calm sentences, small numbers in words', () => {
  assert.equal(summaryLine(0, 0, 0), 'Nothing open. The day is yours.');
  assert.equal(summaryLine(0, 0, 4), 'Four handled. Nothing open.');
  assert.equal(summaryLine(9, 0, 0), 'Nothing needs you. Nine can wait.');
  assert.equal(summaryLine(77, 5, 0), 'Five need you. 72 can wait.');
  assert.equal(summaryLine(1, 1, 3), 'One needs you. Three handled so far.');
  assert.equal(summaryLine(2, 2, 0), 'Two need you. That is all.');
});
