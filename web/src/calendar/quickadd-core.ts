// Quick add (`q`): pure parser for "Lunch with ana@x.example tomorrow 12:30 at Luna" (r2 D5).
// Wall times only (local fields of `now`); the caller adds the display zone.

export interface QuickAdd {
  summary: string;
  allDay: boolean;
  /** 'YYYY-MM-DDTHH:MM' (timed) or 'YYYY-MM-DD' (all-day). */
  start: string;
  /** Timed: wall time; all-day: exclusive date. */
  end: string;
  location: string;
  attendees: string[];
  rrule: string[];
  /** A date, time or rule was recognised (else the text is a title only). */
  matched: boolean;
}

interface Ymd { y: number; m: number; d: number }
interface Tok { raw: string; low: string; used: boolean }
interface TimeHit { min: number; len: number; strong: boolean; pm: boolean | null; bare: boolean }

const DAYS = ['su', 'mo', 'tu', 'we', 'th', 'fr', 'sa'];
const WEEKDAY: Record<string, number> = {
  sun: 0, sunday: 0, sonntag: 0,
  mon: 1, monday: 1, montag: 1, mo: 1,
  tue: 2, tues: 2, tuesday: 2, dienstag: 2, di: 2,
  wed: 3, wednesday: 3, mittwoch: 3, mi: 3,
  thu: 4, thur: 4, thurs: 4, thursday: 4, donnerstag: 4,
  fri: 5, friday: 5, freitag: 5, fr: 5,
  sat: 6, saturday: 6, samstag: 6, sa: 6,
};
// German `do` / `so` are English words: only dates when a time follows.
const WEAK_WEEKDAY: Record<string, number> = { do: 4, so: 0 };
const MONTH: Record<string, number> = {
  jan: 1, january: 1, januar: 1, 'jän': 1, feb: 2, february: 2, februar: 2, mar: 3, march: 3, 'märz': 3, 'mär': 3, mrz: 3,
  apr: 4, april: 4, may: 5, mai: 5, jun: 6, june: 6, juni: 6, jul: 7, july: 7, juli: 7, aug: 8, august: 8,
  sep: 9, sept: 9, september: 9, oct: 10, october: 10, okt: 10, oktober: 10, nov: 11, november: 11,
  dec: 12, december: 12, dez: 12, dezember: 12,
};
const SEP = new Set(['-', 'to', 'until', 'till', 'bis', 'through']);
const FILLER = new Set(['at', 'um', 'on', 'am', 'from', 'von', 'the', 'next', 'this', 'nächsten', 'naechsten', 'den', '@']);
const TIME_CUE = new Set(['at', 'um', 'from', 'von', '@']);

const pad = (n: number): string => String(n).padStart(2, '0');
const ymd = (a: Ymd): string => `${a.y}-${pad(a.m)}-${pad(a.d)}`;
const utc = (a: Ymd): Date => new Date(Date.UTC(a.y, a.m - 1, a.d));
const addDays = (a: Ymd, n: number): Ymd => {
  const t = utc(a);
  t.setUTCDate(t.getUTCDate() + n);
  return { y: t.getUTCFullYear(), m: t.getUTCMonth() + 1, d: t.getUTCDate() };
};
const weekday = (a: Ymd): number => utc(a).getUTCDay();
const before = (a: Ymd, b: Ymd): boolean => ymd(a) < ymd(b);
const valid = (y: number, m: number, d: number): boolean =>
  m >= 1 && m <= 12 && d >= 1 && d <= new Date(Date.UTC(y, m, 0)).getUTCDate();

/** Next date on `wd` from `from` (inclusive). */
function nextWeekday(from: Ymd, wd: number): Ymd {
  return addDays(from, (wd - weekday(from) + 7) % 7);
}

function tokenize(text: string): Tok[] {
  const out: Tok[] = [];
  const s = text.replace(/(\d|\.)\s*[–—]\s*(\d)/g, '$1-$2');
  for (const w of s.split(/\s+/).filter(Boolean)) {
    // Split ranges glued with '-' ("9-10", "24.12.-27.12.") but keep ISO dates and words.
    const m = /^([\d.:apmh]+)-([\d.:apmh]+)$/i.exec(w);
    if (m && !/^\d{4}-\d{1,2}-\d{1,2}$/.test(w)) {
      out.push(tok(m[1]), tok('-'), tok(m[2]));
    } else out.push(tok(w));
  }
  return out;
}
function tok(raw: string): Tok {
  return { raw, low: raw.toLowerCase().replace(/[,;!?]+$/, ''), used: false };
}

/** Year-less dates mean the next occurrence. */
function dated(y: number | null, m: number, d: number, today: Ymd): Ymd | null {
  if (y !== null) {
    if (y < 100) y += 2000;
    return valid(y, m, d) ? { y, m, d } : null;
  }
  if (!valid(today.y, m, d) && !valid(today.y + 1, m, d)) return null;
  const a = { y: today.y, m, d };
  return valid(a.y, m, d) && !before(a, today) ? a : { y: today.y + 1, m, d };
}

function dayNum(s: string | undefined): number | null {
  const m = s ? /^(\d{1,2})(st|nd|rd|th|\.)?,?$/.exec(s) : null;
  return m ? Number(m[1]) : null;
}

function dateAt(t: Tok[], i: number, today: Ymd): { date: Ymd; len: number } | null {
  const w = t[i]?.low;
  if (!w || t[i].used) return null;
  if (w === 'today' || w === 'heute') return { date: today, len: 1 };
  if (w === 'tomorrow' || w === 'morgen' || w === 'tmrw') return { date: addDays(today, 1), len: 1 };
  if (w === 'übermorgen') return { date: addDays(today, 2), len: 1 };
  if (w === 'day' && t[i + 1]?.low === 'after' && t[i + 2]?.low === 'tomorrow') return { date: addDays(today, 2), len: 3 };
  const wk = w.replace(/\.$/, '');
  if (wk in WEEKDAY) return { date: nextWeekday(today, WEEKDAY[wk]), len: 1 };
  if (wk in WEAK_WEEKDAY && t[i + 1] && timeAt(t, i + 1)) return { date: nextWeekday(today, WEAK_WEEKDAY[wk]), len: 1 };
  let m = /^(\d{4})-(\d{1,2})-(\d{1,2})$/.exec(w);
  if (m) {
    const d = dated(Number(m[1]), Number(m[2]), Number(m[3]), today);
    return d ? { date: d, len: 1 } : null;
  }
  m = /^(\d{1,2})\.(\d{1,2})\.(\d{2}|\d{4})?$/.exec(w) ?? /^(\d{1,2})\.(\d{1,2})$/.exec(w);
  if (m) {
    const d = dated(m[3] ? Number(m[3]) : null, Number(m[2]), Number(m[1]), today);
    return d ? { date: d, len: 1 } : null;
  }
  m = /^(\d{1,2})\/(\d{1,2})(?:\/(\d{2}|\d{4}))?$/.exec(w);
  if (m) {
    const d = dated(m[3] ? Number(m[3]) : null, Number(m[1]), Number(m[2]), today);
    return d ? { date: d, len: 1 } : null;
  }
  const year = (j: number): number | null => (t[j] && !t[j].used && /^\d{4}$/.test(t[j].low) ? Number(t[j].low) : null);
  const mon = MONTH[wk];
  if (mon) {
    const d = dayNum(t[i + 1]?.low);
    if (d !== null && !t[i + 1].used) {
      const y = year(i + 2);
      const r = dated(y, mon, d, today);
      return r ? { date: r, len: y === null ? 2 : 3 } : null;
    }
    return null;
  }
  const d = dayNum(w);
  if (d !== null) {
    let j = i + 1;
    if (t[j]?.low === 'of') j++;
    const mo = t[j] && !t[j].used ? MONTH[t[j].low.replace(/\.$/, '')] : undefined;
    if (mo) {
      const y = year(j + 1);
      const r = dated(y, mo, d, today);
      return r ? { date: r, len: j - i + (y === null ? 1 : 2) } : null;
    }
  }
  return null;
}

function timeAt(t: Tok[], i: number): TimeHit | null {
  const w = t[i]?.low;
  if (!w || t[i].used) return null;
  if (w === 'noon' || w === 'mittag') return { min: 720, len: 1, strong: true, pm: null, bare: false };
  if (w === 'midnight' || w === 'mitternacht') return { min: 0, len: 1, strong: true, pm: null, bare: false };
  const m = /^(\d{1,2})(?::(\d{2}))?(am|pm|a|p|h|uhr)?$/.exec(w);
  if (!m) return null;
  let suf = m[3] ?? '';
  let len = 1;
  const next = t[i + 1]?.low;
  if (!suf && next && !t[i + 1].used && ['am', 'pm', 'uhr', 'a.m.', 'p.m.'].includes(next)) {
    suf = next.replace(/\./g, '');
    len = 2;
  }
  let h = Number(m[1]);
  const mi = m[2] ? Number(m[2]) : 0;
  if (mi > 59) return null;
  let pm: boolean | null = null;
  if (suf === 'am' || suf === 'a' || suf === 'pm' || suf === 'p') {
    if (h < 1 || h > 12) return null;
    pm = suf.startsWith('p');
    h = (h % 12) + (pm ? 12 : 0);
  } else if (h > 23) return null;
  const strong = Boolean(m[2] || suf);
  const bare = pm === null && !m[1].startsWith('0') && h >= 1 && h <= 6;
  return { min: h * 60 + mi, len, strong, pm, bare };
}

function durationAt(t: Tok[], i: number): { min: number; len: number } | null {
  if (t[i]?.low !== 'for' && t[i]?.low !== 'für') return null;
  const a = t[i + 1]?.low ?? '';
  let m = /^(\d+(?:[.,]\d+)?)(m|min|mins|minutes?|h|hrs?|hours?|std)?$/.exec(a);
  if (!m) {
    m = /^(\d+)h(\d{1,2})m?$/.exec(a);
    return m ? { min: Number(m[1]) * 60 + Number(m[2]), len: 2 } : null;
  }
  let unit = m[2];
  let len = 2;
  const nxt = t[i + 2]?.low;
  if (!unit && nxt && /^(m|min|mins|minutes?|h|hrs?|hours?|std|stunden?)$/.test(nxt)) {
    unit = nxt;
    len = 3;
  }
  if (!unit) return null;
  const n = Number(m[1].replace(',', '.'));
  const min = unit.startsWith('h') || unit.startsWith('s') ? Math.round(n * 60) : Math.round(n);
  return min > 0 ? { min, len } : null;
}

function mark(t: Tok[], i: number, len: number): void {
  for (let k = i; k < i + len; k++) t[k].used = true;
}

const isAddr = (s: string): boolean => /^<?[^\s@<>,]+@[^\s@<>,]+\.[a-z]{2,}>?$/i.test(s);

function guests(t: Tok[]): string[] {
  const out: string[] = [];
  for (let i = 0; i < t.length; i++) {
    if (t[i].used || (t[i].low !== 'with' && t[i].low !== 'mit') || !isAddr(t[i + 1]?.low ?? '')) continue;
    t[i].used = true;
    let j = i + 1;
    while (j < t.length && !t[j].used) {
      const w = t[j].low;
      if (isAddr(w)) out.push(w.replace(/^<|>$/g, ''));
      else if (!['and', 'und', '&', ',', 'with', 'mit'].includes(w) || !isAddr(t[j + 1]?.low ?? '')) break;
      t[j].used = true;
      j++;
    }
  }
  return [...new Set(out)];
}

interface Repeat { freq: string; interval: number; days: number[] | 'start' | null }

function repeatAt(t: Tok[], i: number): { r: Repeat; len: number } | null {
  if (t[i].used || (t[i].low !== 'every' && t[i].low !== 'jeden' && t[i].low !== 'jede')) return null;
  let j = i + 1;
  let interval = 1;
  const n = t[j]?.low;
  if (n === 'other') {
    interval = 2;
    j++;
  } else if (n && /^\d+$/.test(n) && Number(n) > 1) {
    interval = Number(n);
    j++;
  }
  const u = (t[j]?.low ?? '').replace(/s$/, '');
  const units: Record<string, [string, Repeat['days']]> = {
    day: ['DAILY', null], tag: ['DAILY', null], week: ['WEEKLY', 'start'], woche: ['WEEKLY', 'start'],
    month: ['MONTHLY', null], monat: ['MONTHLY', null], year: ['YEARLY', null], jahr: ['YEARLY', null],
  };
  if (u in units) return { r: { freq: units[u][0], interval, days: units[u][1] }, len: j - i + 1 };
  if (u === 'weekday' || u === 'werktag') return { r: { freq: 'WEEKLY', interval: 1, days: [1, 2, 3, 4, 5] }, len: j - i + 1 };
  // Day list: "mon,wed", "mon and wed", "tue thu".
  const days: number[] = [];
  let k = j;
  while (k < t.length && !t[k].used) {
    const parts = t[k].low.split(',').filter(Boolean);
    const ds = parts.map((p) => WEEKDAY[p.replace(/\.$/, '')] ?? WEAK_WEEKDAY[p.replace(/\.$/, '')]);
    if (parts.length && ds.every((d) => d !== undefined)) days.push(...ds);
    else if (!(days.length && ['and', 'und', '&', ','].includes(t[k].low))) break;
    k++;
  }
  if (!days.length) return null;
  if (['and', 'und', '&', ','].includes(t[k - 1].low)) k--;
  return { r: { freq: 'WEEKLY', interval, days: [...new Set(days)].sort((a, b) => ((a + 6) % 7) - ((b + 6) % 7)) }, len: k - i };
}

function ruleLine(r: Repeat, start: Ymd): string[] {
  let s = `RRULE:FREQ=${r.freq}`;
  if (r.interval > 1) s += `;INTERVAL=${r.interval}`;
  const days = r.days === 'start' ? [weekday(start)] : r.days;
  if (days) s += `;BYDAY=${days.map((d) => DAYS[d].toUpperCase()).join(',')}`;
  return [s];
}

/** Parse a quick-add line relative to `now` (local wall clock). */
export function parseEvent(text: string, now: Date): QuickAdd {
  const today: Ymd = { y: now.getFullYear(), m: now.getMonth() + 1, d: now.getDate() };
  const nowMin = now.getHours() * 60 + now.getMinutes();
  const t = tokenize(text);
  const attendees = guests(t);

  let repeat: Repeat | null = null;
  for (let i = 0; i < t.length && !repeat; i++) {
    const r = repeatAt(t, i);
    if (r) {
      repeat = r.r;
      mark(t, i, r.len);
    }
  }

  let date: Ymd | null = null;
  let endDate: Ymd | null = null;
  for (let i = 0; i < t.length && !date; i++) {
    const r = dateAt(t, i, today);
    if (!r) continue;
    date = r.date;
    mark(t, i, r.len);
    const j = i + r.len;
    if (t[j] && !t[j].used && SEP.has(t[j].low)) {
      const e = dateAt(t, j + 1, today);
      if (e) {
        endDate = before(e.date, date) ? { ...e.date, y: e.date.y + 1 } : e.date;
        mark(t, j, 1 + e.len);
      }
    }
  }

  let dur: number | null = null;
  for (let i = 0; i < t.length && dur === null; i++) {
    const r = durationAt(t, i);
    if (r) {
      dur = r.min;
      mark(t, i, r.len);
    }
  }

  let start: TimeHit | null = null;
  let end: TimeHit | null = null;
  const prevUsed = (i: number): boolean => i > 0 && t[i - 1].used;
  const cue = (i: number): boolean => i > 0 && !t[i - 1].used && TIME_CUE.has(t[i - 1].low);
  for (const pass of ['strong', 'weak']) {
    for (let i = 0; i < t.length && !start; i++) {
      const h = timeAt(t, i);
      if (!h) continue;
      const sep = t[i + h.len] && !t[i + h.len].used && SEP.has(t[i + h.len].low) ? timeAt(t, i + h.len + 1) : null;
      const nextUsed = t[i + h.len]?.used ?? false;
      const last = i + h.len === t.length && i > 0;
      const ok = pass === 'strong' ? h.strong || (sep?.strong ?? false) : cue(i) || prevUsed(i) || nextUsed || sep !== null || last;
      if (!ok) continue;
      start = h;
      mark(t, i, h.len);
      if (sep) {
        end = sep;
        mark(t, i + h.len, 1 + sep.len);
      }
    }
  }

  // Fillers before consumed tokens, then `at <place>` up to the next consumed token.
  let location = '';
  for (let i = 0; i < t.length; i++) {
    if (t[i].used) continue;
    const w = t[i].low;
    if (w.startsWith('@') && w.length > 1 && !location) {
      const parts = [t[i].raw.slice(1)];
      t[i].used = true;
      for (let j = i + 1; j < t.length && !t[j].used; j++) {
        parts.push(t[j].raw);
        t[j].used = true;
      }
      location = parts.join(' ');
      continue;
    }
    if (!FILLER.has(w)) continue;
    if (t[i + 1]?.used) t[i].used = true;
    else if ((w === 'at' || w === '@') && t[i + 1] && !location) {
      const parts: string[] = [];
      t[i].used = true;
      for (let j = i + 1; j < t.length && !t[j].used; j++) {
        parts.push(t[j].raw);
        t[j].used = true;
      }
      location = parts.join(' ');
    }
  }
  location = location.replace(/[,;]+$/, '').trim();
  const summary = t
    .filter((x) => !x.used)
    .map((x) => x.raw)
    .join(' ')
    .replace(/^[\s,;:–-]+|[\s,;:–-]+$/g, '')
    .replace(/\s{2,}/g, ' ');

  const matched = Boolean(date || start || repeat);
  let startMin: number | null = null;
  let endMin: number | null = null;
  if (start) {
    let s = start.min;
    let e = end ? end.min : null;
    if (end && start.pm === null && end.pm === true && s < 720 && s + 720 < (e as number)) s += 720;
    else if (start.bare && !(end && end.pm === false)) s += 720;
    if (end && e !== null) {
      if (end.bare && !start.bare && e + 720 > s && e < 720) e += 720;
      else if (end.bare && start.bare) e += 720;
      if (e <= s) e += e < 720 && e + 720 > s ? 720 : 1440;
    }
    startMin = s;
    endMin = e ?? s + (dur ?? 60);
  }

  // Start date: explicit, else the next day matching the rule / time.
  let day = date;
  if (!day) {
    const fits = (d: Ymd): boolean => {
      if (repeat && Array.isArray(repeat.days) && !repeat.days.includes(weekday(d))) return false;
      return !(ymd(d) === ymd(today) && startMin !== null && startMin <= nowMin);
    };
    day = today;
    for (let k = 0; k < 8 && !fits(day); k++) day = addDays(today, k + 1);
  }
  const rrule = repeat ? ruleLine(repeat, day) : [];

  if (startMin === null || endDate) {
    const last = endDate ?? day;
    return { summary, allDay: true, start: ymd(day), end: ymd(addDays(last, 1)), location, attendees, rrule, matched };
  }
  const at = (base: Ymd, min: number): string => {
    const d = addDays(base, Math.floor(min / 1440));
    const r = min % 1440;
    return `${ymd(d)}T${pad(Math.floor(r / 60))}:${pad(r % 60)}`;
  };
  return {
    summary,
    allDay: false,
    start: at(day, startMin),
    end: at(day, endMin as number),
    location,
    attendees,
    rrule,
    matched,
  };
}

const WD = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
const MO = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
const dayLabel = (s: string): string => {
  const [y, m, d] = s.slice(0, 10).split('-').map(Number);
  return `${WD[weekday({ y, m, d })]} ${d} ${MO[m - 1]}`;
};

/** Live preview line under the quick-add field: "Tue 15 Dec, 12:30-13:30 · Luna · 1 guest · repeats". */
export function previewLine(q: QuickAdd): string {
  const parts: string[] = [];
  if (q.allDay) {
    const [y, m, d] = q.end.split('-').map(Number);
    const last = ymd(addDays({ y, m, d }, -1));
    parts.push(last === q.start ? `${dayLabel(q.start)}, all day` : `${dayLabel(q.start)} - ${dayLabel(last)}, all day`);
  } else {
    const sameDay = q.start.slice(0, 10) === q.end.slice(0, 10);
    parts.push(`${dayLabel(q.start)}, ${q.start.slice(11)}-${sameDay ? '' : `${dayLabel(q.end)} `}${q.end.slice(11)}`);
  }
  if (q.location) parts.push(q.location);
  if (q.attendees.length) parts.push(`${q.attendees.length} guest${q.attendees.length > 1 ? 's' : ''}`);
  if (q.rrule.length) parts.push('repeats');
  return `${q.summary || '(no title)'} · ${parts.join(' · ')}`;
}
