// Activity axis of the Projects view (pure; tested in project-axis-core.test.ts). The server sends
// the project's messages as points (`project_timeline::encode`); this module places them on one
// horizontal axis, merges circles that would touch into bigger ones, and computes zoom ranges,
// tick and tooltip texts. Drawing: project-axis.ts (projects chunk).

export interface Pt { at: number; sent: boolean; thr: string }
export interface Range { from: number; to: number }
export interface Cluster {
  x: number; r: number; n: number; sent: number; recv: number;
  first: number; last: number;
  /** Thread of the newest message (opened by a click on a circle that cannot zoom). */
  thr: string;
  /** Sum of member x (the centre is the mean). */
  sx: number;
}

export const R_MIN = 4;
export const R_MAX = 14;
/** Free pixels kept between two circles. */
export const GAP = 3;
/** A cluster spanning less than this (seconds) opens its thread instead of zooming. */
export const MIN_ZOOM = 60;

/** `data-t0`, `data-thr`, `data-pts` (see `project_timeline::encode`) -> points, oldest first. */
export function decode(t0: number, thr: string, pts: string): Pt[] {
  const ids = thr.trim() ? thr.trim().split(/\s+/) : [];
  const out: Pt[] = [];
  for (const tok of pts.trim() ? pts.trim().split(/\s+/) : []) {
    const m = /^([0-9a-z]+)([+-])([0-9a-z]+)$/.exec(tok);
    if (!m) continue;
    const thrid = ids[parseInt(m[3], 36)];
    if (thrid === undefined) continue;
    out.push({ at: t0 + parseInt(m[1], 36), sent: m[2] === '+', thr: thrid });
  }
  return out.sort((a, b) => a.at - b.at);
}

/** Circle radius for n messages: grows with the square root, capped. */
export const radius = (n: number): number => Math.min(R_MAX, R_MIN + 2.2 * Math.sqrt(Math.max(0, n - 1)));

/** Horizontal inset so the biggest circle at either end stays inside the axis. */
export const PAD = R_MAX + 2;

/** x of a time in a range on an axis `width` px wide. */
export function xOf(at: number, r: Range, width: number): number {
  const span = r.to - r.from;
  if (span <= 0) return width / 2;
  return PAD + ((at - r.from) / span) * Math.max(0, width - 2 * PAD);
}

function merge(a: Cluster, b: Cluster): Cluster {
  const n = a.n + b.n;
  const sx = a.sx + b.sx;
  return {
    n, sx, x: sx / n, r: radius(n),
    sent: a.sent + b.sent, recv: a.recv + b.recv,
    first: Math.min(a.first, b.first), last: Math.max(a.last, b.last),
    thr: b.last >= a.last ? b.thr : a.thr,
  };
}

/**
 * Circles for the points inside `r` (inclusive), left to right. Neighbours whose circles would
 * come closer than `GAP` px merge (repeatedly, as a merged circle is bigger), so no two overlap.
 */
export function layout(pts: Pt[], r: Range, width: number): Cluster[] {
  const out: Cluster[] = [];
  for (const p of pts) {
    if (p.at < r.from || p.at > r.to) continue;
    const x = xOf(p.at, r, width);
    let c: Cluster = { x, sx: x, n: 1, r: radius(1), sent: p.sent ? 1 : 0, recv: p.sent ? 0 : 1, first: p.at, last: p.at, thr: p.thr };
    while (out.length) {
      const top = out[out.length - 1];
      if (c.x - top.x >= top.r + c.r + GAP) break;
      c = merge(out.pop() as Cluster, c);
    }
    out.push(c);
  }
  return out;
}

/** The whole project: first mail to now (or the newest mail when the clock is behind). */
export const rootRange = (pts: Pt[], now: number): Range =>
  pts.length ? { from: pts[0].at, to: Math.max(now, pts[pts.length - 1].at) } : { from: now, to: now };

/** What a click on a circle does: open its thread, or zoom to its first..last mail. */
export const action = (c: Cluster): 'open' | 'zoom' => (c.n === 1 || c.last - c.first < MIN_ZOOM ? 'open' : 'zoom');

/** Range of a zoom into a circle: its first mail at the left edge, its last at the right edge. */
export const zoomRange = (c: Cluster): Range => ({ from: c.first, to: c.last });

const MON = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
const pad2 = (n: number): string => String(n).padStart(2, '0');
const sameDay = (a: Date, b: Date): boolean => a.toDateString() === b.toDateString();

/** "Mar 3" (this year), "Mar 3, 2025" (other year); `time` adds " 14:05". Local time. */
export function fmtDay(ts: number, now: number, time = false): string {
  const d = new Date(ts * 1000);
  const y = d.getFullYear() === new Date(now * 1000).getFullYear() ? '' : `, ${d.getFullYear()}`;
  return `${MON[d.getMonth()]} ${d.getDate()}${y}${time ? ` ${pad2(d.getHours())}:${pad2(d.getMinutes())}` : ''}`;
}

/** "Mar 3 – Apr 9", "Mar 3, 09:10 – 14:05" (one day), "Mar 3, 14:05" (one moment). */
export function fmtRange(from: number, to: number, now: number): string {
  const a = new Date(from * 1000);
  const b = new Date(to * 1000);
  if (to - from < MIN_ZOOM) return fmtDay(from, now, true).replace(/ (\d\d:\d\d)$/, ', $1');
  if (sameDay(a, b)) return `${fmtDay(from, now)}, ${pad2(a.getHours())}:${pad2(a.getMinutes())} – ${pad2(b.getHours())}:${pad2(b.getMinutes())}`;
  return `${fmtDay(from, now)} – ${fmtDay(to, now)}`;
}

/** Tooltip / label text of a circle: counts, then the date range. */
export function tipText(c: Cluster, now: number): [string, string] {
  const parts = [c.sent ? `${c.sent} sent` : '', c.recv ? `${c.recv} received` : ''].filter(Boolean);
  return [parts.join(' · '), fmtRange(c.first, c.last, now)];
}

/** Labels under the axis ends: the left date, and "Today" (root) or the right date (zoomed). */
export function edgeLabels(r: Range, root: boolean, now: number): [string, string] {
  const time = r.to - r.from < 2 * 86_400;
  return [fmtDay(r.from, now, time), root ? 'Today' : fmtDay(r.to, now, time)];
}

export interface Tick { x: number; label: string }

/**
 * Tick marks between the ends: years, months, days or hours, the finest unit that keeps labels
 * at least `minPx` apart; ticks too close to an end label are dropped.
 */
export function ticks(r: Range, width: number, minPx = 56, edgePx = 52): Tick[] {
  const span = r.to - r.from;
  if (span <= 0 || width <= 2 * PAD) return [];
  const pxPerSec = (width - 2 * PAD) / span;
  const units: { sec: number; step: (d: Date) => void; floor: (d: Date) => void; label: (d: Date) => string }[] = [
    { sec: 3_600 * 6, floor: (d) => d.setHours(Math.floor(d.getHours() / 6) * 6, 0, 0, 0), step: (d) => d.setHours(d.getHours() + 6), label: (d) => `${pad2(d.getHours())}:00` },
    { sec: 86_400, floor: (d) => d.setHours(0, 0, 0, 0), step: (d) => d.setDate(d.getDate() + 1), label: (d) => `${MON[d.getMonth()]} ${d.getDate()}` },
    { sec: 7 * 86_400, floor: (d) => { d.setHours(0, 0, 0, 0); d.setDate(d.getDate() - ((d.getDay() + 6) % 7)); }, step: (d) => d.setDate(d.getDate() + 7), label: (d) => `${MON[d.getMonth()]} ${d.getDate()}` },
    { sec: 30 * 86_400, floor: (d) => { d.setHours(0, 0, 0, 0); d.setDate(1); }, step: (d) => d.setMonth(d.getMonth() + 1), label: (d) => (d.getMonth() ? MON[d.getMonth()] : String(d.getFullYear())) },
    { sec: 365 * 86_400, floor: (d) => { d.setHours(0, 0, 0, 0); d.setMonth(0, 1); }, step: (d) => d.setFullYear(d.getFullYear() + 1), label: (d) => String(d.getFullYear()) },
  ];
  const u = units.find((x) => x.sec * pxPerSec >= minPx);
  if (!u) return [];
  const d = new Date(r.from * 1000);
  u.floor(d);
  const out: Tick[] = [];
  for (let i = 0; i < 400; i++) {
    u.step(d);
    const at = d.getTime() / 1000;
    if (at >= r.to) break;
    const x = xOf(at, r, width);
    if (x - PAD < edgePx || width - PAD - x < edgePx) continue;
    if (out.length && x - out[out.length - 1].x < minPx) continue;
    out.push({ x, label: u.label(d) });
  }
  return out;
}
