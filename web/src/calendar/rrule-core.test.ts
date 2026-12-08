import { test } from 'node:test';
import assert from 'node:assert/strict';
import { build, describe, nthWeekday, parse, presetId, presets } from './rrule-core.ts';
import type { Rule } from './rrule-core.ts';

test('build: key order, interval, until, count', () => {
  assert.deepEqual(
    build({ freq: 'WEEKLY', interval: 2, byday: ['MO', 'WE'], until: '2026-12-31' }),
    ['RRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE;UNTIL=20261231T235959Z'],
  );
  assert.deepEqual(build({ freq: 'DAILY', interval: 1, byday: [], count: 5 }), [
    'RRULE:FREQ=DAILY;COUNT=5',
  ]);
  assert.deepEqual(
    build({ freq: 'YEARLY', interval: 1, byday: [], bymonthday: 15, bymonth: 12 }),
    ['RRULE:FREQ=YEARLY;BYMONTHDAY=15;BYMONTH=12'],
  );
});

test('nthWeekday', () => {
  assert.deepEqual(nthWeekday('2026-12-15'), { n: 3, last: false, weekday: 'TU' });
  assert.deepEqual(nthWeekday('2026-12-29'), { n: 5, last: true, weekday: 'TU' });
  assert.deepEqual(nthWeekday('2026-12-25'), { n: 4, last: true, weekday: 'FR' });
  assert.deepEqual(nthWeekday('2026-12-01'), { n: 1, last: false, weekday: 'TU' });
});

test('presets for a mid-month date', () => {
  const p = presets('2026-12-15');
  assert.deepEqual(
    p.map((x) => x.id),
    ['none', 'daily', 'weekly', 'monthly-day', 'monthly-nth', 'yearly', 'weekdays'],
  );
  assert.deepEqual(
    p.map((x) => x.label),
    [
      'Does not repeat',
      'Daily',
      'Weekly on Tuesday',
      'Monthly on day 15',
      'Monthly on the third Tuesday',
      'Yearly on 15 December',
      'Every weekday (Mon-Fri)',
    ],
  );
  assert.deepEqual(p[0]!.lines, []);
  assert.deepEqual(p[1]!.lines, ['RRULE:FREQ=DAILY']);
  assert.deepEqual(p[2]!.lines, ['RRULE:FREQ=WEEKLY;BYDAY=TU']);
  assert.deepEqual(p[3]!.lines, ['RRULE:FREQ=MONTHLY;BYMONTHDAY=15']);
  assert.deepEqual(p[4]!.lines, ['RRULE:FREQ=MONTHLY;BYDAY=3TU']);
  assert.deepEqual(p[5]!.lines, ['RRULE:FREQ=YEARLY']);
  assert.deepEqual(p[6]!.lines, ['RRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR']);
});

test('presets for a date in the last week of the month', () => {
  const p = presets('2026-12-29');
  assert.equal(p[4]!.label, 'Monthly on the last Tuesday');
  assert.deepEqual(p[4]!.lines, ['RRULE:FREQ=MONTHLY;BYDAY=-1TU']);
  assert.equal(p[3]!.label, 'Monthly on day 29');
  assert.equal(p[5]!.label, 'Yearly on 29 December');
  const q = presets('2026-12-25');
  assert.equal(q[4]!.label, 'Monthly on the fourth Friday');
  assert.deepEqual(q[4]!.lines, ['RRULE:FREQ=MONTHLY;BYDAY=4FR']);
});

test('round trip', () => {
  const rules: Rule[] = [
    { freq: 'DAILY', interval: 1, byday: [] },
    { freq: 'DAILY', interval: 3, byday: [], count: 4 },
    { freq: 'WEEKLY', interval: 2, byday: ['MO', 'WE'], until: '2026-12-31' },
    { freq: 'MONTHLY', interval: 1, byday: ['-1FR'] },
    { freq: 'MONTHLY', interval: 1, byday: [], bymonthday: 15 },
    { freq: 'YEARLY', interval: 2, byday: [], bymonth: 12, bymonthday: 15 },
  ];
  for (const r of rules) {
    const lines = build(r);
    const p = parse(lines);
    assert.equal(p.kind, 'rule');
    if (p.kind === 'rule') assert.deepEqual(build(p.rule), lines);
  }
});

test('parse: none, ignored keys, until forms', () => {
  assert.deepEqual(parse([]), { kind: 'none' });
  const p = parse(['RRULE:FREQ=WEEKLY;WKST=MO;BYDAY=TU;UNTIL=20261231T120000Z']);
  assert.deepEqual(p, {
    kind: 'rule',
    rule: { freq: 'WEEKLY', interval: 1, byday: ['TU'], until: '2026-12-31' },
  });
  const q = parse(['RRULE:FREQ=DAILY;UNTIL=20270105']);
  assert.equal(q.kind === 'rule' && q.rule.until, '2027-01-05');
});

test('parse: unknown rules are custom', () => {
  const cases: string[][] = [
    ['RRULE:FREQ=WEEKLY', 'EXDATE:20261222T090000Z'],
    ['RRULE:FREQ=DAILY', 'RDATE:20261222T090000Z'],
    ['RRULE:FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1'],
    ['RRULE:FREQ=DAILY;BYHOUR=9'],
    ['RRULE:FREQ=HOURLY'],
    ['RRULE:FREQ=DAILY', 'RRULE:FREQ=WEEKLY'],
    ['RRULE:FREQ=MONTHLY;BYMONTHDAY=1,15'],
    ['garbage'],
    ['RRULE:nonsense'],
  ];
  for (const c of cases) assert.deepEqual(parse(c), { kind: 'custom', lines: c }, c.join('|'));
});

test('presetId', () => {
  for (const p of presets('2026-12-15')) assert.equal(presetId(p.lines, '2026-12-15'), p.id);
  assert.equal(presetId(['RRULE:FREQ=WEEKLY;BYDAY=TU;WKST=MO'], '2026-12-15'), 'weekly');
  assert.equal(presetId(['RRULE:FREQ=WEEKLY;BYDAY=MO'], '2026-12-15'), 'custom');
  assert.equal(presetId(['RRULE:FREQ=DAILY;INTERVAL=2'], '2026-12-15'), 'custom');
  assert.equal(presetId(['RRULE:FREQ=DAILY', 'EXDATE:20261222'], '2026-12-15'), 'custom');
});

test('describe', () => {
  const d = (l: string) => describe([l]);
  assert.equal(describe([]), 'Does not repeat');
  assert.equal(d('RRULE:FREQ=DAILY'), 'Daily');
  assert.equal(d('RRULE:FREQ=DAILY;INTERVAL=2'), 'Every 2 days');
  assert.equal(d('RRULE:FREQ=WEEKLY;BYDAY=TU'), 'Weekly on Tuesday');
  assert.equal(
    d('RRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE'),
    'Every 2 weeks on Monday, Wednesday',
  );
  assert.equal(d('RRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR'), 'Every weekday');
  assert.equal(d('RRULE:FREQ=WEEKLY'), 'Weekly');
  assert.equal(d('RRULE:FREQ=MONTHLY;BYMONTHDAY=15'), 'Monthly on day 15');
  assert.equal(d('RRULE:FREQ=MONTHLY;BYDAY=3TU'), 'Monthly on the third Tuesday');
  assert.equal(d('RRULE:FREQ=MONTHLY;BYDAY=-1FR'), 'Monthly on the last Friday');
  assert.equal(d('RRULE:FREQ=MONTHLY'), 'Monthly');
  assert.equal(d('RRULE:FREQ=YEARLY'), 'Yearly');
  assert.equal(d('RRULE:FREQ=YEARLY;INTERVAL=3'), 'Every 3 years');
  assert.equal(d('RRULE:FREQ=DAILY;UNTIL=20261231T235959Z'), 'Daily, until 31 Dec 2026');
  assert.equal(d('RRULE:FREQ=DAILY;COUNT=10'), 'Daily, 10 times');
  assert.equal(d('RRULE:FREQ=DAILY;COUNT=1'), 'Daily, once');
  assert.equal(d('RRULE:FREQ=HOURLY'), 'Custom rule (edit in Google Calendar)');
});
