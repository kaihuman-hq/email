import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import {
  draftFromEvent, toInput, patchFrom, validate, inclusiveEnd, exclusiveEnd, wallTime,
  movePatch, resizePatch, inverse, inputFromEvent, scopeOptions, guestsToNotify,
  needsNotifyChoice, whatHappens,
} from './edit-core.ts';
import type { CalEvent, Draft } from './edit-core.ts';

const fx = JSON.parse(readFileSync(new URL('./fixture.json', import.meta.url), 'utf8'));
const TZ = 'Europe/Berlin';
const base: CalEvent = fx.events.find((e: CalEvent) => !e.all_day && !e.recurring_id && e.rrule.length === 0);

function ev(o: Partial<CalEvent> = {}): CalEvent {
  return { ...base, ...o };
}
const att = (email: string, me = false) => ({ email, name: '', status: 'accepted', optional: false, me });

test('wallTime across DST in Europe/Berlin and a +13 zone', () => {
  // 2026-03-29 00:30 UTC = 01:30 CET; 01:30 UTC = 03:30 CEST (02:xx skipped)
  assert.equal(wallTime(Date.UTC(2026, 2, 29, 0, 30) / 1000, TZ), '2026-03-29T01:30');
  assert.equal(wallTime(Date.UTC(2026, 2, 29, 1, 30) / 1000, TZ), '2026-03-29T03:30');
  assert.equal(wallTime(Date.UTC(2026, 11, 8, 23, 0) / 1000, 'Pacific/Auckland'), '2026-12-09T12:00');
  assert.equal(wallTime(Date.UTC(2026, 11, 8, 23, 5) / 1000, 'UTC'), '2026-12-08T23:05');
  assert.equal(wallTime(Date.UTC(2026, 11, 8, 23, 0) / 1000, TZ), '2026-12-09T00:00');
});

test('draftFromEvent and toInput', () => {
  const d = draftFromEvent(ev({ attendees: [att('me@example.com', true), att('a@x.com')] }), 'UTC');
  assert.equal(d.tz, TZ);
  assert.equal(d.start, wallTime(base.start_ts, TZ));
  assert.deepEqual(d.attendees, ['a@x.com']);
  const i = toInput({ ...d, summary: '  Hi ' });
  assert.equal(i.summary, 'Hi');
  assert.deepEqual(i.start, { local: d.start, tz: TZ });
  const ad = draftFromEvent(ev({ all_day: true, start_date: '2026-12-10', end_date: '2026-12-11', tz: '' }), 'UTC');
  assert.equal(ad.tz, 'UTC');
  assert.deepEqual(toInput(ad).end, { date: '2026-12-11' });
});

test('validate', () => {
  const d = draftFromEvent(base, TZ);
  assert.equal(validate(d), null);
  assert.equal(validate({ ...d, summary: '' }), null);
  assert.equal(validate({ ...d, end: d.start }), 'End must be after start');
  assert.equal(validate({ ...d, start: 'nope' }), 'Invalid date');
  assert.equal(validate({ ...d, attendees: ['bad'] }), 'Invalid address: bad');
  const ad: Draft = { ...d, allDay: true, start: '2026-12-10', end: '2026-12-10' };
  assert.equal(validate(ad), 'End must be after start');
  assert.equal(validate({ ...ad, end: '2026-12-11' }), null);
  assert.equal(validate({ ...ad, end: '2026-13-40' }), 'Invalid date');
});

test('inclusive / exclusive end', () => {
  assert.equal(inclusiveEnd('2026-03-01'), '2026-02-28');
  assert.equal(exclusiveEnd('2026-12-31'), '2027-01-01');
});

test('patchFrom keeps only changed keys', () => {
  const a = draftFromEvent(ev({ attendees: [att('A@x.com')] }), TZ);
  assert.deepEqual(patchFrom(a, { ...a }), {});
  assert.deepEqual(patchFrom(a, { ...a, summary: 'New', location: 'Here' }), { summary: 'New', location: 'Here' });
  assert.deepEqual(patchFrom(a, { ...a, attendees: ['a@x.com'] }), {});
  assert.deepEqual(Object.keys(patchFrom(a, { ...a, attendees: ['a@x.com', 'b@x.com'] })), ['attendees']);
  const p = patchFrom(a, { ...a, end: '2099-01-01T10:00' });
  assert.deepEqual(Object.keys(p).sort(), ['end', 'start']);
  assert.deepEqual(Object.keys(patchFrom(a, { ...a, tz: 'UTC' })).sort(), ['end', 'start']);
  assert.deepEqual(patchFrom(a, { ...a, rrule: ['RRULE:FREQ=DAILY'] }), { rrule: ['RRULE:FREQ=DAILY'] });
  assert.deepEqual(patchFrom(a, { ...a, meet: true }), { meet: true });
});

test('movePatch timed and all-day, resizePatch', () => {
  const m = movePatch(base, 60, 'UTC');
  assert.deepEqual(m.start, { local: wallTime(base.start_ts + 3600, TZ), tz: TZ });
  assert.deepEqual(m.end, { local: wallTime(base.end_ts + 3600, TZ), tz: TZ });
  const ad = ev({ all_day: true, start_date: '2026-12-10', end_date: '2026-12-11' });
  const m2 = movePatch(ad, 2 * 1440, TZ);
  assert.deepEqual(m2.start, { date: '2026-12-12' });
  assert.deepEqual(m2.end, { date: '2026-12-13' });
  const r = resizePatch(base, base.end_ts + 1800, TZ);
  assert.deepEqual(Object.keys(r), ['end']);
  assert.deepEqual(r.end, { local: wallTime(base.end_ts + 1800, TZ), tz: TZ });
});

test('inverse of create, move, edit, delete', () => {
  assert.deepEqual(inverse({ kind: 'create', event: ev() }, TZ), { kind: 'delete', id: base.id });
  const mv = movePatch(base, 30, TZ);
  const u = inverse({ kind: 'update', before: base, patch: mv }, TZ);
  assert.deepEqual(u, {
    kind: 'update', id: base.id,
    patch: { start: { local: wallTime(base.start_ts, TZ), tz: TZ }, end: { local: wallTime(base.end_ts, TZ), tz: TZ } },
  });
  const e = inverse({ kind: 'update', before: base, patch: { summary: 'X', location: 'Y' } }, TZ);
  assert.deepEqual(e, { kind: 'update', id: base.id, patch: { summary: base.summary, location: base.location } });
  const del = inverse({ kind: 'delete', event: base }, TZ);
  assert.equal(del?.kind, 'create');
  assert.deepEqual(del && del.kind === 'create' ? del.input : null, inputFromEvent(base, TZ));
});

test('inverse null cases', () => {
  const rec = ev({ recurring_id: 'm1' });
  assert.equal(inverse({ kind: 'delete', event: rec, scope: 'all' }, TZ), null);
  assert.equal(inverse({ kind: 'delete', event: rec, scope: 'following' }, TZ), null);
  assert.notEqual(inverse({ kind: 'delete', event: rec, scope: 'this' }, TZ), null);
  assert.equal(inverse({ kind: 'update', before: rec, patch: { summary: 'x' }, scope: 'following' }, TZ), null);
  assert.notEqual(inverse({ kind: 'update', before: rec, patch: { summary: 'x' }, scope: 'all' }, TZ), null);
  // unknown rrule of an instance is not invented
  const u = inverse({ kind: 'update', before: rec, patch: { rrule: [] }, scope: 'all' }, TZ);
  assert.deepEqual(u, { kind: 'update', id: rec.id, patch: {} });
});

test('scopeOptions', () => {
  assert.deepEqual(scopeOptions(base), []);
  assert.deepEqual(scopeOptions(ev({ recurring_id: 'm' })), ['this', 'following', 'all']);
  assert.deepEqual(scopeOptions(ev({ rrule: ['RRULE:FREQ=DAILY'] }), { summary: 'x' }), ['this', 'following', 'all']);
  assert.deepEqual(scopeOptions(ev({ recurring_id: 'm' }), { rrule: [] }), ['following', 'all']);
  assert.deepEqual(scopeOptions(base, { rrule: ['RRULE:FREQ=DAILY'] }), []);
});

test('guestsToNotify', () => {
  const e = ev({ organizer: 'org@x.com', attendees: [att('org@x.com'), att('me@example.com', true), att('a@x.com')] });
  const d = draftFromEvent(e, TZ);
  assert.equal(guestsToNotify(e, d), 1);
  assert.equal(guestsToNotify(e, { ...d, attendees: ['b@x.com', 'C@x.com'] }), 3);
  assert.equal(guestsToNotify(null, { ...d, attendees: [] }), 0);
  assert.equal(needsNotifyChoice(e, d), true);
  assert.equal(needsNotifyChoice(base, draftFromEvent(base, TZ)), false);
});

test('whatHappens', () => {
  const d = draftFromEvent(base, TZ);
  assert.equal(whatHappens(d, { isNew: true, notify: true }), 'Saves to Google Calendar');
  const g = { ...d, attendees: ['a@x.com', 'b@x.com'] };
  assert.equal(whatHappens(g, { isNew: true, notify: true }), 'Saves to Google Calendar · invites 2 guests');
  assert.equal(whatHappens(g, { isNew: true, notify: false }), 'Saves to Google Calendar · guests not notified');
  const b = ev({ attendees: [att('a@x.com'), att('b@x.com'), att('c@x.com')] });
  assert.equal(whatHappens({ ...g, attendees: ['a@x.com', 'b@x.com', 'c@x.com'] }, { isNew: false, before: b, notify: true }),
    'Saves to Google Calendar · updates 3 guests');
  assert.equal(whatHappens({ ...g, attendees: ['a@x.com', 'b@x.com'] }, { isNew: false, before: b, notify: true }),
    'Saves to Google Calendar · updates 2 guests · removes 1 guest');
  assert.equal(whatHappens({ ...d, rrule: ['RRULE:FREQ=DAILY'], meet: true }, { isNew: true, notify: true }),
    'Saves to Google Calendar · repeats · adds Google Meet');
});

test('zonedTs inverts wallTime, also around DST', async () => {
  const { zonedTs, wallTime } = await import('./edit-core.ts');
  for (const [w, tz] of [['2026-12-15T10:00', 'Europe/Berlin'], ['2026-03-29T03:30', 'Europe/Berlin'], ['2026-10-25T01:30', 'Europe/Berlin'], ['2026-12-15T10:00', 'Pacific/Auckland'], ['2026-07-01T00:00', 'America/New_York']]) {
    assert.equal(wallTime(zonedTs(w, tz), tz), w);
  }
  assert.equal(zonedTs('2026-12-15T10:00', 'UTC'), Date.UTC(2026, 11, 15, 10) / 1000);
});
