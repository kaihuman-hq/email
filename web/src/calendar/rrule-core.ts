// Pure RRULE helpers for the event editor: build / parse / presets / describe.
export type Freq = 'DAILY' | 'WEEKLY' | 'MONTHLY' | 'YEARLY';

export interface Rule {
  freq: Freq;
  interval: number;
  byday: string[];
  bymonthday?: number;
  bymonth?: number;
  until?: string;
  count?: number;
}

export type PresetId =
  | 'none'
  | 'daily'
  | 'weekly'
  | 'monthly-day'
  | 'monthly-nth'
  | 'yearly'
  | 'weekdays';

export type Parsed =
  | { kind: 'none' }
  | { kind: 'rule'; rule: Rule }
  | { kind: 'custom'; lines: string[] };

const FREQS: string[] = ['DAILY', 'WEEKLY', 'MONTHLY', 'YEARLY'];
const DAYS = ['SU', 'MO', 'TU', 'WE', 'TH', 'FR', 'SA'];
const DAY_NAMES = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];
const MONTHS = [
  'January',
  'February',
  'March',
  'April',
  'May',
  'June',
  'July',
  'August',
  'September',
  'October',
  'November',
  'December',
];
const ORD = ['', 'first', 'second', 'third', 'fourth', 'fifth'];
const WEEKDAYS = ['MO', 'TU', 'WE', 'TH', 'FR'];
const CUSTOM = 'Custom rule (edit in Google Calendar)';

export function build(rule: Rule): string[] {
  const p = [`FREQ=${rule.freq}`];
  if (rule.interval > 1) p.push(`INTERVAL=${rule.interval}`);
  if (rule.byday.length) p.push(`BYDAY=${rule.byday.join(',')}`);
  if (rule.bymonthday !== undefined) p.push(`BYMONTHDAY=${rule.bymonthday}`);
  if (rule.bymonth !== undefined) p.push(`BYMONTH=${rule.bymonth}`);
  if (rule.until) p.push(`UNTIL=${rule.until.replace(/-/g, '')}T235959Z`);
  if (rule.count !== undefined) p.push(`COUNT=${rule.count}`);
  return [`RRULE:${p.join(';')}`];
}

function int(s: string): number | null {
  return /^-?\d+$/.test(s) ? Number(s) : null;
}

export function parse(lines: string[]): Parsed {
  if (lines.length === 0) return { kind: 'none' };
  const custom: Parsed = { kind: 'custom', lines };
  if (lines.length !== 1) return custom;
  const line = lines[0]!;
  if (!line.startsWith('RRULE:')) return custom;
  const rule: Rule = { freq: 'DAILY', interval: 1, byday: [] };
  let freq = false;
  for (const part of line.slice(6).split(';')) {
    const i = part.indexOf('=');
    if (i < 0) return custom;
    const k = part.slice(0, i).toUpperCase();
    const v = part.slice(i + 1);
    if (k === 'FREQ') {
      if (!FREQS.includes(v)) return custom;
      rule.freq = v as Freq;
      freq = true;
    } else if (k === 'INTERVAL') {
      const n = int(v);
      if (n === null || n < 1) return custom;
      rule.interval = n;
    } else if (k === 'BYDAY') {
      const items = v.split(',');
      if (!items.every((d) => /^(-?[1-5])?(MO|TU|WE|TH|FR|SA|SU)$/.test(d))) return custom;
      rule.byday = items;
    } else if (k === 'BYMONTHDAY') {
      const n = int(v);
      if (n === null || n === 0 || n < -31 || n > 31) return custom;
      rule.bymonthday = n;
    } else if (k === 'BYMONTH') {
      const n = int(v);
      if (n === null || n < 1 || n > 12) return custom;
      rule.bymonth = n;
    } else if (k === 'UNTIL') {
      const m = /^(\d{4})(\d{2})(\d{2})(T\d{6}Z)?$/.exec(v);
      if (!m) return custom;
      rule.until = `${m[1]}-${m[2]}-${m[3]}`;
    } else if (k === 'COUNT') {
      const n = int(v);
      if (n === null || n < 1) return custom;
      rule.count = n;
    } else if (k !== 'WKST') {
      return custom;
    }
  }
  return freq ? { kind: 'rule', rule } : custom;
}

function ymd(date: string): { y: number; m: number; d: number } {
  const [y, m, d] = date.split('-').map(Number);
  return { y: y!, m: m!, d: d! };
}

export function nthWeekday(date: string): { n: number; last: boolean; weekday: string } {
  const { y, m, d } = ymd(date);
  const weekday = DAYS[new Date(Date.UTC(y, m - 1, d)).getUTCDay()]!;
  const dim = new Date(Date.UTC(y, m, 0)).getUTCDate();
  return { n: Math.ceil(d / 7), last: d + 7 > dim, weekday };
}

function dayName(code: string): string {
  return DAY_NAMES[DAYS.indexOf(code)] ?? code;
}

export function presets(date: string): { id: PresetId; label: string; lines: string[] }[] {
  const { m, d } = ymd(date);
  const { n, last, weekday } = nthWeekday(date);
  const useLast = n === 5 && last;
  const ord = useLast ? -1 : n;
  const name = dayName(weekday);
  const r = (rule: Partial<Rule> & { freq: Freq }): string[] =>
    build({ interval: 1, byday: [], ...rule });
  return [
    { id: 'none', label: 'Does not repeat', lines: [] },
    { id: 'daily', label: 'Daily', lines: r({ freq: 'DAILY' }) },
    { id: 'weekly', label: `Weekly on ${name}`, lines: r({ freq: 'WEEKLY', byday: [weekday] }) },
    {
      id: 'monthly-day',
      label: `Monthly on day ${d}`,
      lines: r({ freq: 'MONTHLY', bymonthday: d }),
    },
    {
      id: 'monthly-nth',
      label: `Monthly on the ${useLast ? 'last' : ORD[n]} ${name}`,
      lines: r({ freq: 'MONTHLY', byday: [`${ord}${weekday}`] }),
    },
    { id: 'yearly', label: `Yearly on ${d} ${MONTHS[m - 1]}`, lines: r({ freq: 'YEARLY' }) },
    {
      id: 'weekdays',
      label: 'Every weekday (Mon-Fri)',
      lines: r({ freq: 'WEEKLY', byday: WEEKDAYS }),
    },
  ];
}

function norm(lines: string[]): string {
  const p = parse(lines);
  if (p.kind === 'none') return 'none';
  if (p.kind === 'custom') return 'custom:' + lines.join('\n');
  return build(p.rule)[0]!;
}

export function presetId(lines: string[], date: string): PresetId | 'custom' {
  const want = norm(lines);
  for (const p of presets(date)) if (norm(p.lines) === want) return p.id;
  return 'custom';
}

function ordDay(item: string): string {
  const m = /^(-?\d)?([A-Z]{2})$/.exec(item)!;
  const o = m[1] === undefined ? '' : m[1] === '-1' ? 'last ' : `${ORD[Number(m[1])] ?? m[1]} `;
  return `the ${o}${dayName(m[2]!)}`;
}

function dateText(iso: string): string {
  const { y, m, d } = ymd(iso);
  return `${d} ${MONTHS[m - 1]!.slice(0, 3)} ${y}`;
}

export function describe(lines: string[]): string {
  const p = parse(lines);
  if (p.kind === 'none') return 'Does not repeat';
  if (p.kind === 'custom') return CUSTOM;
  const r = p.rule;
  const one = r.interval === 1;
  let s: string;
  if (r.freq === 'DAILY') s = one ? 'Daily' : `Every ${r.interval} days`;
  else if (r.freq === 'WEEKLY') {
    const isWd =
      r.byday.length === 5 && WEEKDAYS.every((d) => r.byday.includes(d)) && one;
    if (isWd) s = 'Every weekday';
    else {
      s = one ? 'Weekly' : `Every ${r.interval} weeks`;
      if (r.byday.length) s += ` on ${r.byday.map(dayName).join(', ')}`;
    }
  } else if (r.freq === 'MONTHLY') {
    s = one ? 'Monthly' : `Every ${r.interval} months`;
    if (r.bymonthday !== undefined) s += ` on day ${r.bymonthday}`;
    else if (r.byday.length) s += ` on ${r.byday.map(ordDay).join(', ')}`;
  } else {
    s = one ? 'Yearly' : `Every ${r.interval} years`;
  }
  if (r.until) s += `, until ${dateText(r.until)}`;
  else if (r.count !== undefined) s += r.count === 1 ? ', once' : `, ${r.count} times`;
  return s;
}
