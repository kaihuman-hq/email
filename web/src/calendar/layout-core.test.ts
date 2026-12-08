import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { bandSpan, columns, hue, isBand, lanes, layDays, look, monthCells, monthFit, splitByDay, type Piece, type ToLocal } from './layout-core.ts';
import { addDays, toDay } from './dates-core.ts';
import type { CalEvent } from './types.ts';

/** Fixed-offset wall clock (minutes east of UTC). */
const fixed = (off: number): ToLocal => (ts) => {
  const ms = (ts + off * 60) * 1000;
  const d = new Date(ms);
  return { day: toDay(ms), minutes: d.getUTCHours() * 60 + d.getUTCMinutes() };
};
const utc = fixed(0);
const T = (iso: string) => Date.parse(`${iso}Z`) / 1000;
const ev = (o: Partial<CalEvent>): CalEvent => ({
  id: 'x', etag: '', recurring_id: null, ical_uid: '', all_day: false, start_ts: 0, end_ts: 0, start_date: null,
  end_date: null, tz: '', status: 'confirmed', summary: '', location: '', description: '', html_link: '', meet_link: '',
  organizer: '', is_organizer: true, my_status: '', attendees: [], rrule: [], color: '', ...o,
});
const p = (id: string, start: number, end: number): Piece => ({ id, day: 'd', start, end, head: true, tail: true });
const cols = (ps: Piece[]) => Object.fromEntries(columns(ps).map((x) => [x.id, [x.col, x.cols, x.span]]));

test('three overlapping events form one 3-column cluster', () => {
  assert.deepEqual(cols([p('a', 540, 630), p('b', 570, 660), p('c', 600, 630), p('d', 700, 760)]), {
    a: [0, 3, 1], b: [1, 3, 1], c: [2, 3, 1], d: [0, 1, 1],
  });
});

test('pieces expand right into free columns', () => {
  // a 9-11, b 9-10, c 9-10, d 10-11 reuses column 1 and may take column 2 as well.
  assert.deepEqual(cols([p('a', 540, 660), p('b', 540, 600), p('c', 540, 600), p('d', 600, 660)]), {
    a: [0, 3, 1], b: [1, 3, 1], c: [2, 3, 1], d: [1, 3, 2],
  });
  // Longer first: b takes column 0; c reuses column 1 once a has ended.
  assert.deepEqual(cols([p('a', 540, 600), p('b', 540, 720), p('c', 630, 660)]), { a: [1, 2, 1], b: [0, 2, 1], c: [1, 2, 1] });
});

test('15 minute minimum counts for overlap', () => {
  // a 10:00-10:05 is drawn 15 min high, so b at 10:10 collides.
  assert.deepEqual(cols([p('a', 600, 605), p('b', 610, 640)]), { a: [0, 2, 1], b: [1, 2, 1] });
  assert.deepEqual(cols([p('a', 600, 605), p('b', 615, 640)]), { a: [0, 1, 1], b: [0, 1, 1] });
});

test('midnight split; an end at 00:00 stays on the day before', () => {
  const night = ev({ id: 'n', start_ts: T('2026-12-10T21:30:00'), end_ts: T('2026-12-11T05:15:00') });
  assert.deepEqual(splitByDay(night, utc), [
    { id: 'n', day: '2026-12-10', start: 1290, end: 1440, head: true, tail: false },
    { id: 'n', day: '2026-12-11', start: 0, end: 315, head: false, tail: true },
  ]);
  const late = ev({ id: 'l', start_ts: T('2026-12-10T23:00:00'), end_ts: T('2026-12-11T00:00:00') });
  assert.deepEqual(splitByDay(late, utc), [{ id: 'l', day: '2026-12-10', start: 1380, end: 1440, head: true, tail: true }]);
  // In UTC+2 the same instant is 01:00 on the 11th.
  assert.equal(splitByDay(late, fixed(120)).length, 1);
  assert.equal(splitByDay(late, fixed(120))[0]!.day, '2026-12-11');
});

test('24 h or longer goes to the band', () => {
  assert.equal(isBand(ev({ start_ts: 0, end_ts: 86_399 })), false);
  assert.equal(isBand(ev({ start_ts: 0, end_ts: 86_400 })), true);
  assert.equal(isBand(ev({ all_day: true })), true);
  const long = ev({ id: 'g', start_ts: T('2026-12-10T12:00:00'), end_ts: T('2026-12-12T00:00:00') });
  assert.deepEqual(bandSpan(long, utc), { id: 'g', start: '2026-12-10', end: '2026-12-12' });
  const allDay = ev({ id: 'h', all_day: true, start_date: '2026-12-25', end_date: '2026-12-26' });
  assert.deepEqual(bandSpan(allDay, fixed(-600)), { id: 'h', start: '2026-12-25', end: '2026-12-26' });
});

test('lanes across a week border', () => {
  const week = Array.from({ length: 7 }, (_, i) => addDays('2026-12-14', i));
  const next = Array.from({ length: 7 }, (_, i) => addDays('2026-12-21', i));
  const spans = [
    { id: 'trip', start: '2026-12-12', end: '2026-12-16' }, // from the week before
    { id: 'conf', start: '2026-12-15', end: '2026-12-23' }, // into the next week
    { id: 'day', start: '2026-12-15', end: '2026-12-16' },
    { id: 'late', start: '2026-12-16', end: '2026-12-17' },
  ];
  assert.deepEqual(lanes(spans, week), [
    { id: 'trip', lane: 0, from: 0, to: 2, contL: true, contR: false },
    { id: 'conf', lane: 1, from: 1, to: 7, contL: false, contR: true },
    { id: 'day', lane: 2, from: 1, to: 2, contL: false, contR: false },
    { id: 'late', lane: 0, from: 2, to: 3, contL: false, contR: false },
  ]);
  assert.deepEqual(lanes(spans, next), [{ id: 'conf', lane: 0, from: 0, to: 2, contL: true, contR: false }]);
});

test('month grid 5 vs 6 rows', () => {
  assert.equal(monthCells('2026-12-01').length / 7, 5);
  assert.equal(monthCells('2026-08-20').length / 7, 6);
  assert.equal(monthCells('2026-08-20', 0).length / 7, 6);
  assert.equal(monthCells('2026-02-10', 0).length / 7, 4); // Feb 2026 Sun 1 .. Sat 28
});

test('month overflow: 12 events on one day leave room for "+n more"', () => {
  const f = monthFit(0, [[], []], [12, 2], 4);
  assert.deepEqual(f, { lanes: 0, shown: [3, 2], more: [9, 0] });
  // Bars: 5 lanes, cap 4 -> 3 lanes shown, the rest counted per day.
  const g = monthFit(5, [[0, 1, 2, 3, 4], [0]], [0, 1], 4);
  assert.deepEqual(g, { lanes: 3, shown: [0, 1], more: [2, 0] });
  assert.deepEqual(monthFit(1, [[0]], [2], 4), { lanes: 1, shown: [2], more: [0] });
});

test('DST: wall positions, a 23 h day keeps its rows', () => {
  // Fake zone: +60 before 2026-03-29T01:00Z, +120 after (Central Europe spring forward).
  const switchTs = T('2026-03-29T01:00:00');
  const cet: ToLocal = (ts) => fixed(ts < switchTs ? 60 : 120)(ts);
  const e = ev({ id: 'd', start_ts: T('2026-03-29T00:30:00'), end_ts: T('2026-03-29T01:30:00') });
  // 01:30 local -> 03:30 local: one real hour, drawn from wall 01:30 to wall 03:30.
  assert.deepEqual(splitByDay(e, cet), [{ id: 'd', day: '2026-03-29', start: 90, end: 210, head: true, tail: true }]);
  const late = ev({ id: 'z', start_ts: T('2026-03-29T21:00:00'), end_ts: T('2026-03-29T22:00:00') });
  assert.deepEqual(splitByDay(late, cet)[0], { id: 'z', day: '2026-03-29', start: 1380, end: 1440, head: true, tail: true });
});

test('fixture: week of 14 Dec lays out without overlap errors', () => {
  const fx = JSON.parse(readFileSync(new URL('./fixture.json', import.meta.url), 'utf8')) as { events: CalEvent[] };
  const days = Array.from({ length: 7 }, (_, i) => addDays('2026-12-14', i));
  const laid = layDays(fx.events, days, utc);
  assert.ok(laid.band.some((l) => l.id === 'evtrip' && l.from === 0 && l.to === 3));
  assert.ok(!laid.timed.get('2026-12-22'), 'outside the week');
  for (const ps of laid.timed.values()) for (const x of ps) assert.ok(x.col + x.span <= x.cols);
  // the D9 overflow day: 12 timed events on 18 Dec
  assert.ok((laid.timed.get('2026-12-18') ?? []).length >= 12);
  // cancelled instances are hidden
  assert.ok(![...laid.timed.values()].flat().some((x) => x.id === 'evweekly_20261222'));
});

test('hue and look', () => {
  assert.equal(hue({ color: '200', ical_uid: 'a', id: 'a' }), 200);
  const h = hue({ color: '', ical_uid: 'evx@google.com', id: 'evx' });
  assert.ok(h >= 0 && h < 360);
  assert.equal(h, hue({ color: '', ical_uid: 'evx@google.com', id: 'other' }));
  assert.equal(look(ev({ my_status: 'needsAction' })), 'invite');
  assert.equal(look(ev({ my_status: 'declined' })), 'declined');
  assert.equal(look(ev({ status: 'tentative' })), 'tentative');
  assert.equal(look(ev({})), 'normal');
});
