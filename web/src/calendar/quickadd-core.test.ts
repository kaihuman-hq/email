import { test } from 'node:test';
import assert from 'node:assert/strict';
import { parseEvent, previewLine } from './quickadd-core.ts';

// Tuesday 2026-12-08 10:00 local wall clock (local getters only, so TZ-independent).
const NOW = new Date(2026, 11, 8, 10, 0);

type Row = [string, Partial<ReturnType<typeof parseEvent>>];
const rows: Row[] = [
  // dates
  ['Dentist today', { summary: 'Dentist', allDay: true, start: '2026-12-08', end: '2026-12-09' }],
  ['Dentist tomorrow', { allDay: true, start: '2026-12-09', end: '2026-12-10' }],
  ['Dentist morgen', { summary: 'Dentist', start: '2026-12-09' }],
  ['Party übermorgen', { summary: 'Party', start: '2026-12-10' }],
  ['Party day after tomorrow', { summary: 'Party', start: '2026-12-10' }],
  ['Gym fri', { summary: 'Gym', start: '2026-12-11', allDay: true }],
  ['Gym friday', { start: '2026-12-11' }],
  ['Gym on friday', { summary: 'Gym', start: '2026-12-11' }],
  ['Gym next mon', { summary: 'Gym', start: '2026-12-14' }],
  ['Gym tue', { start: '2026-12-08' }],
  ['Turnen mo', { summary: 'Turnen', start: '2026-12-14' }],
  ['Turnen di 18:00', { start: '2026-12-08T18:00', end: '2026-12-08T19:00' }],
  ['Turnen do 18:00', { summary: 'Turnen', start: '2026-12-10T18:00' }],
  ['Things to do', { summary: 'Things to do', matched: false }],
  ['Party 24.12.', { summary: 'Party', allDay: true, start: '2026-12-24', end: '2026-12-25' }],
  ['Party am 24.12.', { summary: 'Party', start: '2026-12-24' }],
  ['Party 24.12.2027', { start: '2027-12-24' }],
  ['Party 12/24', { start: '2026-12-24' }],
  ['Party 2026-12-24', { start: '2026-12-24' }],
  ['Party dec 24', { summary: 'Party', start: '2026-12-24' }],
  ['Party 24 dec', { summary: 'Party', start: '2026-12-24' }],
  ['Party december 24th', { summary: 'Party', start: '2026-12-24' }],
  ['Party 24. dezember', { summary: 'Party', start: '2026-12-24' }],
  ['Party 24 dez', { start: '2026-12-24' }],
  ['Review 3 jan', { start: '2027-01-03' }],
  ['Review 1.12.', { start: '2027-12-01' }],
  // times
  ['Call 9:30', { summary: 'Call', allDay: false, start: '2026-12-09T09:30', end: '2026-12-09T10:30' }],
  ['Call 15:00', { start: '2026-12-08T15:00', end: '2026-12-08T16:00' }],
  ['Call 9am tomorrow', { summary: 'Call', start: '2026-12-09T09:00' }],
  ['Call 3pm', { summary: 'Call', start: '2026-12-08T15:00' }],
  ['Call 3 pm', { summary: 'Call', start: '2026-12-08T15:00' }],
  ['Call at 3', { summary: 'Call', start: '2026-12-08T15:00' }],
  ['Call um 15 uhr', { summary: 'Call', start: '2026-12-08T15:00' }],
  ['Lunch noon', { summary: 'Lunch', start: '2026-12-08T12:00', end: '2026-12-08T13:00' }],
  ['Dentist fri 9', { summary: 'Dentist', start: '2026-12-11T09:00' }],
  ['Dentist 9', { summary: 'Dentist', start: '2026-12-09T09:00' }],
  ['Buy 2 apples tomorrow', { summary: 'Buy 2 apples', allDay: true, start: '2026-12-09' }],
  ['Call 12am', { start: '2026-12-09T00:00' }],
  // ranges and durations
  ['Workshop 9-10 tomorrow', { summary: 'Workshop', start: '2026-12-09T09:00', end: '2026-12-09T10:00' }],
  ['Workshop 9:30-11 tomorrow', { start: '2026-12-09T09:30', end: '2026-12-09T11:00' }],
  ['Workshop tomorrow 11-1', { start: '2026-12-09T11:00', end: '2026-12-09T13:00' }],
  ['Workshop tomorrow 9 to 10', { summary: 'Workshop', start: '2026-12-09T09:00', end: '2026-12-09T10:00' }],
  ['Workshop tomorrow 9 – 10', { summary: 'Workshop', start: '2026-12-09T09:00', end: '2026-12-09T10:00' }],
  ['Dinner 7-9pm', { start: '2026-12-08T19:00', end: '2026-12-08T21:00' }],
  ['Late shift 22:00-02:00 fri', { start: '2026-12-11T22:00', end: '2026-12-12T02:00' }],
  ['Sync tomorrow 10:00 for 45m', { summary: 'Sync', start: '2026-12-09T10:00', end: '2026-12-09T10:45' }],
  ['Sync tomorrow 10:00 for 1.5h', { end: '2026-12-09T11:30' }],
  ['Sync tomorrow 10:00 for 90 min', { summary: 'Sync', end: '2026-12-09T11:30' }],
  ['Sync tomorrow 10:00 for 2 hours', { summary: 'Sync', end: '2026-12-09T12:00' }],
  ['Trip 24.12.-27.12.', { summary: 'Trip', allDay: true, start: '2026-12-24', end: '2026-12-28' }],
  ['Trip dec 30 to jan 2', { summary: 'Trip', allDay: true, start: '2026-12-30', end: '2027-01-03' }],
  // recurrence
  ['Standup every weekday 9:15', { summary: 'Standup', start: '2026-12-09T09:15', rrule: ['RRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR'] }],
  ['Water plants every day', { summary: 'Water plants', allDay: true, rrule: ['RRULE:FREQ=DAILY'] }],
  ['1:1 every week fri 14:00', { summary: '1:1', start: '2026-12-11T14:00', rrule: ['RRULE:FREQ=WEEKLY;BYDAY=FR'] }],
  ['Rent every month 1.1.', { summary: 'Rent', start: '2027-01-01', rrule: ['RRULE:FREQ=MONTHLY'] }],
  ['Birthday every year 3 jan', { summary: 'Birthday', rrule: ['RRULE:FREQ=YEARLY'] }],
  ['Yoga every mon,wed 18:00', { summary: 'Yoga', start: '2026-12-09T18:00', rrule: ['RRULE:FREQ=WEEKLY;BYDAY=MO,WE'] }],
  ['Yoga every mon and wed 7am', { summary: 'Yoga', start: '2026-12-09T07:00', rrule: ['RRULE:FREQ=WEEKLY;BYDAY=MO,WE'] }],
  ['Review every other week thu', { summary: 'Review', start: '2026-12-10', rrule: ['RRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=TH'] }],
  // place and guests
  ['Lunch tomorrow 12:30 at Luna', { summary: 'Lunch', location: 'Luna', start: '2026-12-09T12:30' }],
  ['Lunch at Luna tomorrow 12:30', { summary: 'Lunch', location: 'Luna' }],
  ['Lunch at 12 at Café Luna Berlin', { summary: 'Lunch', start: '2026-12-08T12:00', location: 'Café Luna Berlin' }],
  ['Lunch @ Luna fri', { summary: 'Lunch', location: 'Luna', start: '2026-12-11' }],
  ['Lunch @Luna fri', { summary: 'Lunch', location: 'Luna' }],
  ['Lunch with ana@x.example tomorrow 12:30 at Luna', { summary: 'Lunch', attendees: ['ana@x.example'], location: 'Luna' }],
  ['Kickoff with a@b.example, c@d.example and e@f.example mon 10', { summary: 'Kickoff', attendees: ['a@b.example', 'c@d.example', 'e@f.example'] }],
  ['Coffee with Ana tomorrow', { summary: 'Coffee with Ana', attendees: [] }],
  // garbage / leftovers
  ['', { summary: '', matched: false, allDay: true, start: '2026-12-08' }],
  ['just some words', { summary: 'just some words', matched: false, rrule: [] }],
  ['Call 99:99', { summary: 'Call 99:99', matched: false }],
  ['Party 31.02.', { summary: 'Party 31.02.', matched: false }],
];

for (const [input, want] of rows) {
  test(`parseEvent: ${input || '(empty)'}`, () => {
    const got = parseEvent(input, NOW);
    for (const [k, v] of Object.entries(want)) assert.deepEqual(got[k as keyof typeof got], v, `${k} of "${input}"`);
  });
}

test('time without date rolls to tomorrow once it has passed today', () => {
  assert.equal(parseEvent('Call 9:59', NOW).start, '2026-12-09T09:59');
  assert.equal(parseEvent('Call 10:00', NOW).start, '2026-12-09T10:00');
  assert.equal(parseEvent('Call 10:01', NOW).start, '2026-12-08T10:01');
});

test('no end means 60 minutes, also across midnight', () => {
  const q = parseEvent('Late call 23:30', NOW);
  assert.equal(q.start, '2026-12-08T23:30');
  assert.equal(q.end, '2026-12-09T00:30');
});

test('preview line', () => {
  assert.equal(
    previewLine(parseEvent('Lunch with ana@x.example tomorrow 12:30 at Luna', NOW)),
    'Lunch · Wed 9 Dec, 12:30-13:30 · Luna · 1 guest',
  );
  assert.equal(previewLine(parseEvent('Trip 24.12.-27.12.', NOW)), 'Trip · Thu 24 Dec - Sun 27 Dec, all day');
  assert.equal(previewLine(parseEvent('every weekday', NOW)), '(no title) · Tue 8 Dec, all day · repeats');
  assert.equal(previewLine(parseEvent('Shift fri 22-2', NOW)), 'Shift · Fri 11 Dec, 22:00-Sat 12 Dec 02:00');
});
