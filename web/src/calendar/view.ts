// Calendar views (read only): day, 3-day (phones), week, month, toolbar, selection, now-line and the
// event / day popovers. Renders into `section#calendar` (the `/calendar` shell); data from `store.ts`.
// DOM contract for the editing package: `docs/workflow-api.md`, "Contract for the browser packages".
import { addDays, fromHash, isDay, localDay, periodDays, step, title, toHash, VIEWS, weekNumber, weekStartFor, type View, type WeekStart } from './dates-core.ts';
import { bandSpan, browserLocal, dayStartTs, hue, isBand, lanes, layDays, look, monthFit, visible, type Lane, type Placed } from './layout-core.ts';
import { store } from './store.ts';
import { initCalendarKeys } from './keys.ts';
import type { Action } from './keys-core.ts';
import type { CalEvent } from './types.ts';

type Sel = { kind: 'ev'; id: string; day: string } | { kind: 'slot'; day: string; minutes: number } | { kind: 'day'; day: string } | null;

const S: { v: View; d: string; sel: Sel; loaded: string } = { v: 'week', d: localDay(new Date()), sel: null, loaded: '' };
let root: HTMLElement | null = null;
let body: HTMLElement | null = null;
let pop: HTMLElement | null = null;
let cap = 4;
let scrollPending = true;
let frame = 0;

const ws: WeekStart = weekStartFor(navigator.language || 'en-GB');
const phone = (): boolean => matchMedia('(max-width: 720px)').matches;
const today = (): string => localDay(new Date());
const nowTs = (): number => Math.floor(Date.now() / 1000);
const displayTz = Intl.DateTimeFormat().resolvedOptions().timeZone;
const tFmt = new Intl.DateTimeFormat(undefined, { hour: 'numeric', minute: '2-digit' });
const fmtTime = (ts: number): string => tFmt.format(ts * 1000);
const dFmt = (o: Intl.DateTimeFormatOptions) => new Intl.DateTimeFormat(undefined, { timeZone: 'UTC', ...o });
const wdShort = dFmt({ weekday: 'short' });
const dayLong = dFmt({ weekday: 'long', day: 'numeric', month: 'long' });
const dayShort = dFmt({ weekday: 'short', day: 'numeric', month: 'short' });
const asUtc = (day: string): number => Date.parse(`${day}T00:00:00Z`);
const weekend = (day: string): boolean => [0, 6].includes(new Date(asUtc(day)).getUTCDay());

function el<K extends keyof HTMLElementTagNameMap>(tag: K, cls = '', text?: string): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
}
const cls = (...c: (string | false | null | undefined)[]): string => c.filter(Boolean).join(' ');
function vars<T extends HTMLElement>(e: T, o: Record<string, string | number>): T {
  for (const [k, v] of Object.entries(o)) e.style.setProperty(k, String(v));
  return e;
}
const emit = (name: string, detail: unknown, cancelable = false): boolean =>
  !root || root.dispatchEvent(new CustomEvent(name, { bubbles: true, cancelable, detail }));

/** https links on Google hosts only (r2 D8). */
function safeUrl(u: string, meet: boolean): string | null {
  try {
    const x = new URL(u);
    if (x.protocol !== 'https:') return null;
    const ok = meet ? x.hostname === 'meet.google.com' : x.hostname === 'google.com' || x.hostname.endsWith('.google.com');
    return ok ? x.href : null;
  } catch { return null; }
}

const writable = (): boolean => (store.meta.loaded ? store.meta.writable : root?.dataset.writable === 'true');
const viewFor = (v: View): View => (phone() ? (v === 'week' ? '3day' : v) : v === '3day' ? 'week' : v);
const days = (): string[] => periodDays(S.v, S.d, ws);
const rangeOf = (ds: string[]): [number, number] => [dayStartTs(addDays(ds[0]!, -1)), dayStartTs(addDays(ds[ds.length - 1]!, 2))];
const events = (ds: string[]): CalEvent[] => store.inRange(...rangeOf(ds)).filter(visible);

// ---------- toolbar ----------

function toolbar(): HTMLElement {
  const bar = el('header', 'cal-bar');
  const btn = (act: string, text: string, key: string, label: string, c = 'cal-btn') => {
    const b = el('button', c);
    b.type = 'button';
    b.dataset.cal = act;
    b.title = `${label} (${key})`;
    b.setAttribute('aria-label', label);
    b.append(text);
    return b;
  };
  const nav = el('span', 'cal-nav');
  nav.append(btn('prev', '‹', 'k', 'Previous', 'cal-btn icon'), btn('next', '›', 'j', 'Next', 'cal-btn icon'));
  const seg = el('div', 'cal-seg');
  seg.setAttribute('role', 'group');
  seg.setAttribute('aria-label', 'View');
  for (const [v, label, key] of [['day', 'Day', 'd'], ['3day', '3 days', 'w'], ['week', 'Week', 'w'], ['month', 'Month', 'm']] as const) {
    const b = el('button', 'cal-segb', label);
    b.type = 'button';
    b.dataset.calView = v;
    b.title = `${label} (${key})`;
    seg.append(b);
  }
  const quick = el('input', 'cal-quick');
  quick.type = 'text';
  quick.dataset.calQuick = '';
  quick.placeholder = 'Quick add';
  quick.setAttribute('aria-label', 'Quick add event (q)');
  quick.autocomplete = 'off';
  const neu = btn('new', 'New', 'c', 'New event', 'cal-btn cal-new');
  const sync = el('span', 'cal-sync');
  sync.dataset.calSync = '';
  const titleEl = el('h2', 'cal-title');
  titleEl.id = 'cal-title';
  bar.append(btn('today', 'Today', 't', 'Today'), nav, titleEl, sync, el('span', 'cal-spacer'), quick, seg, neu);
  return bar;
}

function paintBar(): void {
  if (!root) return;
  const t = root.querySelector('.cal-title');
  if (t) t.textContent = title(S.v, S.d, ws);
  root.querySelectorAll<HTMLElement>('[data-cal-view]').forEach((b) => {
    const v = b.dataset.calView as View;
    b.setAttribute('aria-pressed', String(v === S.v));
    b.hidden = phone() ? v === 'week' : v === '3day';
  });
  const w = writable();
  root.dataset.writable = String(w);
  root.querySelectorAll<HTMLElement>('[data-cal=new], [data-cal-quick]').forEach((b) => { b.hidden = !w; });
  root.querySelector<HTMLElement>('[data-cal=today]')?.toggleAttribute('disabled', days().includes(today()));
  const sync = root.querySelector<HTMLElement>('[data-cal-sync]');
  if (sync) {
    const m = store.meta;
    const [text, state] = m.error
      ? ['Could not load · r retries', 'error']
      : !m.loaded ? ['Loading…', 'stale']
      : !m.connected && !m.writable ? ['Read only', 'ro']
      : m.stale ? ['Updating…', 'stale']
      : [m.synced_at ? `Updated ${fmtTime(m.synced_at)}` : 'Up to date', 'ok'];
    sync.textContent = text;
    sync.dataset.state = state;
  }
}

// ---------- day / 3-day / week ----------

function block(ev: CalEvent, p: Placed): HTMLElement {
  const dur = p.end - p.start;
  const short = dur < 40;
  const b = el('div', cls('cal-ev', `look-${look(ev)}`, ev.end_ts <= nowTs() && 'past', short && 'short', !p.head && 'cont-top', !p.tail && 'cont-bot'));
  b.dataset.ev = ev.id;
  b.tabIndex = -1;
  b.setAttribute('role', 'button');
  // Not the last column: reach into the next one (drawn under the later event), as Google does.
  vars(b, { '--s': p.start, '--d': Math.max(dur, 0), '--c': p.col, '--n': p.cols, '--w': p.span + (p.col + p.span < p.cols ? 0.7 : 0), '--h': hue(ev) });
  const name = ev.summary || '(no title)';
  const when = `${fmtTime(ev.start_ts)} – ${fmtTime(ev.end_ts)}`;
  b.setAttribute('aria-label', `${name}, ${when}`);
  if (short) {
    b.append(el('span', 'tm', fmtTime(ev.start_ts)), el('span', 't', name));
  } else {
    b.append(el('span', 't', name), el('span', 'tm', when));
    if (ev.location && dur >= 75) b.append(el('span', 'loc', ev.location));
  }
  return b;
}

function bar(ev: CalEvent, l: Lane, colBase: number, rowBase: number): HTMLElement {
  const b = el('div', cls('cal-allday', `look-${look(ev)}`, l.contL && 'cont-l', l.contR && 'cont-r', ev.end_ts <= nowTs() && 'past'));
  b.dataset.ev = ev.id;
  b.tabIndex = -1;
  b.setAttribute('role', 'button');
  vars(b, { '--h': hue(ev) });
  b.style.gridColumn = `${l.from + colBase} / ${l.to + colBase}`;
  b.style.gridRow = String(l.lane + rowBase);
  const timed = !ev.all_day ? `${fmtTime(ev.start_ts)} ` : '';
  b.append(el('span', 't', `${timed}${ev.summary || '(no title)'}`));
  return b;
}

function grid(ds: string[], evs: CalEvent[]): HTMLElement {
  const td = today();
  const laid = layDays(evs, ds, browserLocal);
  const byId = new Map(evs.map((e) => [e.id, e]));
  const wrap = vars(el('div', 'cal-days'), { '--n': ds.length });

  const head = el('div', 'cal-head');
  head.append(el('div', 'cal-gutter cal-wkno', S.v === 'day' ? '' : `W${weekNumber(ds[0]!, ws)}`));
  for (const d of ds) {
    const h = el('div', cls('cal-dh', d === td && 'today', weekend(d) && 'we', d < td && 'before'));
    h.append(el('span', 'wd', wdShort.format(asUtc(d))));
    const n = el('button', 'num', String(Number(d.slice(8))));
    n.type = 'button';
    n.dataset.gotoDay = d;
    n.title = dayLong.format(asUtc(d));
    h.append(n);
    head.append(h);
  }

  const band = el('div', 'cal-band');
  band.dataset.allday = '';
  band.append(el('div', 'cal-gutter cal-bandlabel', 'all-day'));
  const bg = el('div', 'cal-band-grid');
  const rowLanes = laid.band.reduce((m, l) => Math.max(m, l.lane + 1), 0);
  const dayLanes = ds.map((_, i) => laid.band.filter((l) => l.from <= i && i < l.to).map((l) => l.lane));
  const fit = monthFit(rowLanes, dayLanes, ds.map(() => 0), 3);
  const extra = fit.more.some((n) => n > 0) ? 1 : 0;
  bg.style.gridTemplateRows = `repeat(${Math.max(fit.lanes + extra, 1)}, var(--cal-chip))`;
  ds.forEach((d, i) => {
    const cell = el('div', cls('cal-bandcell', weekend(d) && 'we'));
    cell.dataset.bandDay = d;
    cell.style.gridColumn = String(i + 1);
    bg.append(cell);
  });
  for (const l of laid.band) if (l.lane < fit.lanes) bg.append(bar(byId.get(l.id)!, l, 1, 1));
  fit.more.forEach((n, i) => {
    if (!n) return;
    const m = el('button', 'cal-more', `+${n}`);
    m.type = 'button';
    m.dataset.more = ds[i]!;
    m.style.gridColumn = String(i + 1);
    m.style.gridRow = String(fit.lanes + 1);
    bg.append(m);
  });
  band.append(bg);

  const sc = el('div', 'cal-scroll');
  const inner = el('div', 'cal-inner');
  const hours = el('div', 'cal-hours');
  for (let h = 1; h < 24; h++) hours.append(vars(el('span', '', `${String(h).padStart(2, '0')}:00`), { '--i': h }));
  const cols = el('div', 'cal-cols');
  for (const d of ds) {
    const c = el('div', cls('cal-col', d === td && 'today', weekend(d) && 'we'));
    c.dataset.day = d;
    for (const p of laid.timed.get(d) ?? []) c.append(block(byId.get(p.id)!, p));
    if (d === td) c.append(vars(el('div', 'cal-now'), { '--m': browserLocal(nowTs()).minutes }));
    if (S.sel?.kind === 'slot' && S.sel.day === d) c.append(vars(el('div', 'cal-slotsel'), { '--s': S.sel.minutes }));
    cols.append(c);
  }
  inner.append(hours, cols);
  sc.append(inner);
  wrap.append(head, band, sc);
  return wrap;
}

// ---------- month ----------

function chip(ev: CalEvent, tag: 'div' | 'button' = 'div'): HTMLElement {
  const c = el(tag, cls('cal-chip', `look-${look(ev)}`, ev.end_ts <= nowTs() && 'past'));
  vars(c, { '--h': hue(ev) });
  c.append(el('span', 'dot'));
  if (!ev.all_day) c.append(el('span', 'tm', fmtTime(ev.start_ts)));
  c.append(el('span', 't', ev.summary || '(no title)'));
  return c;
}

/** Events of one local day: band items covering it first, then timed ones by start. */
function dayEvents(evs: CalEvent[], day: string): CalEvent[] {
  const band = evs.filter((e) => isBand(e)).filter((e) => { const s = bandSpan(e, browserLocal); return s.start <= day && day < s.end; });
  const timed = evs.filter((e) => !isBand(e) && browserLocal(e.start_ts).day === day).sort((a, b) => a.start_ts - b.start_ts);
  return [...band, ...timed];
}

function month(ds: string[], evs: CalEvent[]): HTMLElement {
  const td = today();
  const curMonth = S.d.slice(0, 7);
  const small = phone();
  const m = vars(el('div', cls('cal-month', small && 'compact')), { '--rows': ds.length / 7 });
  const head = el('div', 'cal-mhead');
  head.append(el('span', 'cal-wk'));
  for (const d of ds.slice(0, 7)) head.append(el('span', cls(weekend(d) && 'we'), wdShort.format(asUtc(d))));
  m.append(head);
  const byId = new Map(evs.map((e) => [e.id, e]));
  const spans = evs.filter(isBand).map((e) => bandSpan(e, browserLocal));
  const timed = new Map<string, CalEvent[]>();
  for (const e of evs) {
    if (isBand(e)) continue;
    const d = browserLocal(e.start_ts).day;
    timed.set(d, [...(timed.get(d) ?? []), e]);
  }
  for (const list of timed.values()) list.sort((a, b) => a.start_ts - b.start_ts);

  for (let r = 0; r < ds.length / 7; r++) {
    const rd = ds.slice(r * 7, r * 7 + 7);
    const ln = lanes(spans, rd);
    const row = el('div', 'cal-mrow');
    const wk = el('span', 'cal-wk', String(weekNumber(rd[0]!, ws)));
    row.append(wk);
    if (small) {
      rd.forEach((d, i) => {
        const cell = el('div', cls('cal-cell', d.slice(0, 7) !== curMonth && 'out', d === td && 'today', weekend(d) && 'we'));
        cell.dataset.day = d;
        cell.style.gridColumn = String(i + 2);
        cell.append(el('span', 'num', String(Number(d.slice(8)))));
        const dots = el('span', 'dots');
        for (const e of dayEvents(evs, d).slice(0, 3)) dots.append(vars(el('i', ''), { '--h': hue(e) }));
        cell.append(dots);
        row.append(cell);
      });
      m.append(row);
      continue;
    }
    const rowLanes = ln.reduce((mx, l) => Math.max(mx, l.lane + 1), 0);
    const dayLanes = rd.map((_, i) => ln.filter((l) => l.from <= i && i < l.to).map((l) => l.lane));
    const chips = rd.map((d) => timed.get(d) ?? []);
    const fit = monthFit(rowLanes, dayLanes, chips.map((c) => c.length), cap);
    row.style.gridTemplateRows = `var(--cal-num) ${fit.lanes ? `repeat(${fit.lanes}, var(--cal-chip)) ` : ''}minmax(0, 1fr)`;
    rd.forEach((d, i) => {
      const cell = el('div', cls('cal-cell', d.slice(0, 7) !== curMonth && 'out', d === td && 'today', weekend(d) && 'we'));
      cell.dataset.day = d;
      cell.style.gridColumn = String(i + 2);
      const n = el('button', 'num', String(Number(d.slice(8))));
      n.type = 'button';
      n.dataset.gotoDay = d;
      n.title = dayLong.format(asUtc(d));
      cell.append(n);
      row.append(cell);
    });
    for (const l of ln) if (l.lane < fit.lanes) row.append(bar(byId.get(l.id)!, l, 2, 2));
    rd.forEach((d, i) => {
      const box = el('div', 'cal-chips');
      box.style.gridColumn = String(i + 2);
      box.style.gridRow = String(fit.lanes + 2);
      for (const e of chips[i]!.slice(0, fit.shown[i])) {
        const c = chip(e);
        c.dataset.ev = e.id;
        c.tabIndex = -1;
        c.setAttribute('role', 'button');
        box.append(c);
      }
      if (fit.more[i]) {
        const more = el('button', 'cal-more', `+${fit.more[i]} more`);
        more.type = 'button';
        more.dataset.more = d;
        box.append(more);
      }
      row.append(box);
    });
    m.append(row);
  }
  if (!small) return m;
  // Phones: the selected day's list under the dot grid.
  const wrap = el('div', 'cal-month-phone');
  const day = S.sel?.kind === 'day' ? S.sel.day : S.sel?.day ?? (ds.includes(td) ? td : S.d);
  const list = el('div', 'cal-daylist');
  const h = el('button', 'cal-daylist-head', dayLong.format(asUtc(day)));
  h.type = 'button';
  h.dataset.gotoDay = day;
  list.append(h);
  const items = dayEvents(evs, day);
  if (!items.length) list.append(el('p', 'cal-none', 'No events'));
  for (const e of items) {
    const c = chip(e);
    c.dataset.ev = e.id;
    c.tabIndex = -1;
    c.setAttribute('role', 'button');
    list.append(c);
  }
  wrap.append(m, list);
  return wrap;
}

/** Items per month cell from the rendered row height (layout px, so `--ui-zoom` does not matter). */
function measureCap(): boolean {
  const row = body?.querySelector<HTMLElement>('.cal-month:not(.compact) .cal-mrow');
  if (!row || !root) return false;
  const cs = getComputedStyle(root);
  const chipH = parseFloat(cs.getPropertyValue('--cal-chip')) || 20;
  const numH = parseFloat(cs.getPropertyValue('--cal-num')) || 24;
  const next = Math.max(1, Math.floor((row.offsetHeight - numH - 4) / (chipH + 2)));
  if (next === cap) return false;
  cap = next;
  return true;
}

// ---------- render ----------

function applySel(): void {
  if (!root) return;
  root.querySelectorAll('.sel').forEach((e) => e.classList.remove('sel'));
  const s = S.sel;
  if (s?.kind === 'ev') root.querySelectorAll(`[data-ev="${CSS.escape(s.id)}"]`).forEach((e) => e.classList.add('sel'));
  if (s?.kind === 'day') root.querySelector(`.cal-cell[data-day="${s.day}"]`)?.classList.add('sel');
}

function render(): void {
  frame = 0;
  if (!root?.isConnected || !body) return;
  paintBar();
  const ds = days();
  const evs = events(ds);
  body.dataset.view = S.v;
  const keep = body.querySelector<HTMLElement>('.cal-scroll')?.scrollTop;
  body.replaceChildren(S.v === 'month' ? month(ds, evs) : grid(ds, evs));
  if (S.v === 'month' && measureCap()) body.replaceChildren(month(ds, evs));
  applySel();
  const sc0 = body.querySelector<HTMLElement>('.cal-scroll');
  if (sc0 && keep !== undefined && !scrollPending) sc0.scrollTop = keep;
  if (S.v !== 'month' && scrollPending) {
    const sc = body.querySelector<HTMLElement>('.cal-scroll');
    const col = body.querySelector<HTMLElement>('.cal-col');
    if (sc && col && col.offsetHeight && sc.clientHeight) {
      scrollPending = false;
      const hour = col.offsetHeight / 24;
      const target = ds.includes(today()) ? Math.max(browserLocal(nowTs()).minutes / 60 - 1, 7) : 7;
      sc.scrollTop = Math.round(hour * target);
    }
  }
}

const schedule = (): void => { if (!frame) frame = requestAnimationFrame(render); };

/** Show the current S.v / S.d: hash, data, render. */
function go(scroll = false): void {
  if (!root) return;
  S.v = viewFor(S.v);
  root.dataset.view = S.v;
  root.dataset.date = S.d;
  const hash = toHash({ v: S.v, d: S.d });
  if (location.hash !== hash) history.replaceState(history.state, '', location.pathname + location.search + hash);
  if (scroll) scrollPending = true;
  hidePop();
  const ds = days();
  const key = `${ds[0]}/${ds.length}`;
  if (S.loaded !== key) {
    S.loaded = key;
    void store.get(...rangeOf(ds));
  }
  render();
}

function setView(v: View): void {
  const s = S.sel;
  if (s) S.d = s.day;
  S.v = v;
  go(true);
}

// ---------- popovers ----------

function placePop(anchor: Element): void {
  if (!pop) return;
  const z = parseFloat(getComputedStyle(document.documentElement).zoom) || 1;
  const a = anchor.getBoundingClientRect();
  const p = pop.getBoundingClientRect();
  const vw = innerWidth;
  const vh = innerHeight;
  let left = a.right + 8;
  if (left + p.width > vw - 8) left = a.left - p.width - 8;
  if (left < 8) left = Math.min(Math.max(8, a.left), vw - p.width - 8);
  let top = a.top;
  if (top + p.height > vh - 8) top = vh - p.height - 8;
  pop.style.left = `${Math.max(8, left) / z}px`;
  pop.style.top = `${Math.max(8, top) / z}px`;
}

function showPop(anchor: Element): void {
  if (!pop) return;
  pop.style.left = '-9999px';
  pop.style.top = '0px';
  if (!pop.matches(':popover-open')) pop.showPopover();
  placePop(anchor);
}

function hidePop(): void {
  if (pop?.matches(':popover-open')) pop.hidePopover();
}

const popOpen = (): boolean => !!pop?.matches(':popover-open');

function popHead(text: string, hueVal: number | null): HTMLElement {
  const head = el('div', 'cal-pop-head');
  if (hueVal !== null) head.append(vars(el('span', 'swatch'), { '--h': hueVal }));
  const h = el('h3', '', text);
  h.id = 'cal-pop-title';
  const x = el('button', 'cal-pop-x', '×');
  x.type = 'button';
  x.dataset.popClose = '';
  x.setAttribute('aria-label', 'Close (Esc)');
  head.append(h, x);
  return head;
}

function timeLine(ev: CalEvent): string {
  if (ev.all_day && ev.start_date) {
    const end = addDays(ev.end_date ?? addDays(ev.start_date, 1), -1);
    return end > ev.start_date ? `${dayShort.format(asUtc(ev.start_date))} – ${dayShort.format(asUtc(end))} · all day` : `${dayLong.format(asUtc(ev.start_date))} · all day`;
  }
  const s = browserLocal(ev.start_ts);
  const e = browserLocal(ev.end_ts);
  const sd = dayLong.format(asUtc(s.day));
  return s.day === e.day || (e.minutes === 0 && addDays(s.day, 1) === e.day)
    ? `${sd} · ${fmtTime(ev.start_ts)} – ${fmtTime(ev.end_ts)}`
    : `${sd} ${fmtTime(ev.start_ts)} – ${dayShort.format(asUtc(e.day))} ${fmtTime(ev.end_ts)}`;
}

function zoneLine(ev: CalEvent): string | null {
  if (ev.all_day || !ev.tz || ev.tz === displayTz) return null;
  try {
    const f = new Intl.DateTimeFormat(undefined, { hour: 'numeric', minute: '2-digit', timeZone: ev.tz });
    const city = ev.tz.split('/').pop()!.replace(/_/g, ' ');
    if (f.format(ev.start_ts * 1000) === fmtTime(ev.start_ts)) return null;
    return `${f.format(ev.start_ts * 1000)} – ${f.format(ev.end_ts * 1000)} ${city} time`;
  } catch { return null; }
}

const MARK: Record<string, [string, string]> = {
  accepted: ['✓', 'Accepted'], declined: ['✕', 'Declined'], tentative: ['?', 'Maybe'], needsAction: ['·', 'Awaiting'], '': ['·', 'Awaiting'],
};

function eventPop(ev: CalEvent, anchor: Element): void {
  if (!pop) return;
  pop.replaceChildren();
  pop.className = 'cal-pop';
  pop.dataset.popId = ev.id;
  const lk = look(ev);
  pop.append(popHead(ev.summary || '(no title)', hue(ev)));
  const meta = el('div', 'cal-pop-body');
  meta.append(el('p', 'when', timeLine(ev)));
  const z = zoneLine(ev);
  if (z) meta.append(el('p', 'zone', z));
  if (ev.recurring_id) meta.append(el('p', 'muted', 'Repeating event'));
  if (lk === 'invite') meta.append(el('p', 'state', `Invitation from ${ev.organizer} · not answered`));
  if (lk === 'declined') meta.append(el('p', 'state', 'You declined'));
  if (ev.location) meta.append(el('p', 'where', ev.location));
  const meet = safeUrl(ev.meet_link, true);
  if (meet) {
    const a = el('a', 'meet', 'Join Google Meet');
    a.href = meet;
    a.target = '_blank';
    a.rel = 'noopener noreferrer';
    meta.append(a);
  }
  if (ev.attendees.length) {
    const yes = ev.attendees.filter((a) => a.status === 'accepted').length;
    meta.append(el('p', 'muted', `${ev.attendees.length} guests · ${yes} yes`));
    const ul = el('ul', 'cal-guests');
    for (const a of ev.attendees) {
      const [mark, word] = MARK[a.status] ?? MARK['']!;
      const li = el('li', `st-${a.status || 'none'}`);
      const m = el('span', 'mark', mark);
      m.title = word;
      li.append(m, el('span', 'who', a.me ? `${a.name || a.email} (you)` : a.name || a.email));
      if (a.email === ev.organizer) li.append(el('span', 'org', 'organizer'));
      ul.append(li);
    }
    meta.append(ul);
  }
  if (ev.description) meta.append(el('p', 'cal-desc', ev.description));
  pop.append(meta);

  const acts = el('div', 'cal-pop-acts');
  const w = writable();
  if (w && ev.my_status && !ev.is_organizer) {
    const g = el('div', 'cal-rsvp');
    g.setAttribute('role', 'group');
    g.setAttribute('aria-label', 'Going?');
    g.append(el('span', 'muted', 'Going?'));
    for (const [ans, label, key] of [['accepted', 'Yes', 'y'], ['declined', 'No', 'n'], ['tentative', 'Maybe', 'M']] as const) {
      const b = el('button', 'cal-btn', label);
      b.type = 'button';
      b.dataset.rsvp = ans;
      b.title = `${label} (${key})`;
      b.setAttribute('aria-pressed', String(ev.my_status === ans));
      g.append(b);
    }
    acts.append(g);
  }
  const row = el('div', 'cal-pop-row');
  if (w) {
    for (const [act, label, key] of [['edit', 'Edit', 'e'], ['delete', 'Delete', '#']] as const) {
      const b = el('button', 'cal-btn', label);
      b.type = 'button';
      b.dataset.pop = act;
      b.append(el('kbd', '', key));
      row.append(b);
    }
  }
  const link = safeUrl(ev.html_link, false);
  if (link) {
    const a = el('a', 'cal-btn ghost', 'Open in Google ↗');
    a.href = link;
    a.target = '_blank';
    a.rel = 'noopener noreferrer';
    row.append(a);
  }
  if (row.childElementCount) acts.append(row);
  if (acts.childElementCount) pop.append(acts);
  showPop(anchor);
}

function dayPop(day: string, anchor: Element): void {
  if (!pop) return;
  pop.replaceChildren();
  pop.className = 'cal-pop cal-pop-day';
  delete pop.dataset.popId;
  const head = popHead('', null);
  const h = head.querySelector('h3')!;
  const b = el('button', 'cal-pop-date', dayLong.format(asUtc(day)));
  b.type = 'button';
  b.dataset.gotoDay = day;
  b.title = 'Open day';
  h.append(b);
  pop.append(head);
  const list = el('div', 'cal-pop-list');
  for (const e of dayEvents(events(days()), day)) {
    const c = chip(e, 'button');
    (c as HTMLButtonElement).type = 'button';
    c.dataset.popEv = e.id;
    list.append(c);
  }
  pop.append(list);
  showPop(anchor);
}

/** `cal-open` reaches the document unless the editing package handled it (preventDefault). */
function onOpen(e: Event): void {
  if (e.defaultPrevented || !root) return;
  const id = (e as CustomEvent<{ id: string }>).detail?.id;
  const ev = id ? store.byId(id) : undefined;
  if (!ev) return;
  const anchor = root.querySelector(`.cal-body [data-ev="${CSS.escape(id!)}"].sel`) ?? root.querySelector(`.cal-body [data-ev="${CSS.escape(id!)}"]`) ?? root;
  eventPop(ev, anchor);
}

// ---------- selection and actions ----------

function selectEv(id: string, day: string, open: boolean): void {
  S.sel = { kind: 'ev', id, day };
  applySel();
  const first = root?.querySelector<HTMLElement>(`.cal-body [data-ev="${CSS.escape(id)}"]`);
  first?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  emit('cal-select', { id });
  if (open) emit('cal-open', { id }, true);
}

function selectSlot(day: string, minutes: number): void {
  S.sel = { kind: 'slot', day, minutes };
  if (!days().includes(day)) S.d = day;
  go();
  root?.querySelector('.cal-slotsel')?.scrollIntoView({ block: 'nearest' });
}

function selectDay(day: string): void {
  S.sel = { kind: 'day', day };
  if (!days().includes(day) || (S.v === 'month' && day.slice(0, 7) !== S.d.slice(0, 7))) { S.d = day; go(); }
  else if (phone()) render();
  else applySel();
}

/** Events of the period in time order (band items first per day). */
function ordered(): { id: string; day: string }[] {
  const ds = days();
  const evs = events(ds);
  return ds.flatMap((d) => dayEvents(evs, d).filter((e) => !isBand(e) || bandSpan(e, browserLocal).start === d || d === ds[0]).map((e) => ({ id: e.id, day: d })));
}

function dayOf(evId: string): string {
  const ev = store.byId(evId);
  return ev ? (ev.all_day && ev.start_date ? ev.start_date : browserLocal(ev.start_ts).day) : S.d;
}

function arrow(a: 'left' | 'right' | 'up' | 'down'): void {
  const s = S.sel;
  if (S.v === 'month') {
    const base = s ? s.day : S.d;
    const delta = { left: -1, right: 1, up: -7, down: 7 }[a];
    selectDay(s ? addDays(base, delta) : base);
    return;
  }
  const ds = days();
  if (!s || s.kind === 'day') {
    const d = s?.day ?? (ds.includes(today()) ? today() : ds[0]!);
    selectSlot(d, 9 * 60);
    return;
  }
  if (a === 'left' || a === 'right') {
    const minutes = s.kind === 'slot' ? s.minutes : browserLocal(store.byId(s.id)?.start_ts ?? 0).minutes;
    selectSlot(addDays(s.day, a === 'left' ? -1 : 1), Math.floor(minutes / 30) * 30);
    return;
  }
  const dir = a === 'down' ? 1 : -1;
  const dayList = dayEvents(events(ds), s.day).filter((e) => !isBand(e));
  if (s.kind === 'ev') {
    const i = dayList.findIndex((e) => e.id === s.id);
    const next = dayList[i + dir];
    if (next) selectEv(next.id, s.day, false);
    else {
      const ev = store.byId(s.id);
      const m = ev ? browserLocal(ev.start_ts).minutes : 540;
      selectSlot(s.day, Math.min(1410, Math.max(0, Math.floor(m / 30) * 30 + dir * 30)));
    }
    return;
  }
  const m = Math.min(1410, Math.max(0, s.minutes + dir * 30));
  // Landing on an event's start selects it.
  const hit = dayList.find((e) => { const st = browserLocal(e.start_ts).minutes; return dir > 0 ? st > s.minutes && st <= m : st < s.minutes && st >= m; });
  if (hit) selectEv(hit.id, s.day, false);
  else selectSlot(s.day, m);
}

function tab(dir: 1 | -1): void {
  const list = ordered();
  if (!list.length) return;
  const s = S.sel;
  const i = s?.kind === 'ev' ? list.findIndex((x) => x.id === s.id) : -1;
  const next = list[(i < 0 ? (dir > 0 ? 0 : list.length - 1) : i + dir + list.length) % list.length]!;
  selectEv(next.id, next.day, false);
}

function slotDetail(): { day: string; minutes: number | null } {
  const s = S.sel;
  const ds = days();
  if (s?.kind === 'slot') return { day: s.day, minutes: s.minutes };
  if (s?.kind === 'day') return { day: s.day, minutes: S.v === 'month' ? null : 540 };
  if (s?.kind === 'ev') return { day: s.day, minutes: browserLocal(store.byId(s.id)?.start_ts ?? 0).minutes };
  return { day: ds.includes(today()) ? today() : ds[0]!, minutes: S.v === 'month' ? null : 540 };
}

function act(a: Action): void {
  const s = S.sel;
  switch (a) {
    case 'day': setView('day'); break;
    case 'week': setView('week'); break;
    case 'month': setView('month'); break;
    case 'today': S.d = today(); S.sel = null; go(true); break;
    case 'next': case 'prev': S.d = step(S.v, S.d, a === 'next' ? 1 : -1); S.sel = null; go(); break;
    case 'left': case 'right': case 'up': case 'down': arrow(a); break;
    case 'tab': tab(1); break;
    case 'shift-tab': tab(-1); break;
    case 'open':
      if (s?.kind === 'ev') emit('cal-open', { id: s.id }, true);
      else if (s?.kind === 'day') { S.d = s.day; S.v = 'day'; S.sel = null; go(true); }
      else if (s?.kind === 'slot') emit('cal-slot', slotDetail());
      break;
    case 'new': emit('cal-slot', slotDetail()); break;
    case 'quick': root?.querySelector<HTMLInputElement>('[data-cal-quick]:not([hidden])')?.focus(); break;
    case 'refresh': void store.refresh(true); break;
    case 'escape':
      if (popOpen()) hidePop();
      else if (s) { S.sel = null; if (s.kind === 'slot') render(); else applySel(); }
      break;
    default:
      // edit, delete, yes, no, maybe, undo: the editing package listens for `cal-key`.
      emit('cal-key', { action: a, id: s?.kind === 'ev' ? s.id : null });
  }
}

function onClick(e: MouseEvent): void {
  const t = e.target as Element;
  const hit = <T extends HTMLElement = HTMLElement>(q: string) => t.closest<T>(q);
  let b: HTMLElement | null;
  if ((b = hit('[data-cal]'))) {
    const c = b.dataset.cal!;
    if (c === 'today' || c === 'next' || c === 'prev') act(c);
    else if (c === 'new') act('new');
    return;
  }
  if ((b = hit('[data-cal-view]'))) { setView(b.dataset.calView as View); return; }
  if ((b = hit('[data-goto-day]'))) { S.d = b.dataset.gotoDay!; S.v = 'day'; S.sel = null; go(true); return; }
  if ((b = hit('[data-more]'))) { dayPop(b.dataset.more!, b); return; }
  if ((b = hit('[data-pop-close]'))) { hidePop(); return; }
  if ((b = hit('[data-pop-ev]'))) {
    const ev = store.byId(b.dataset.popEv!);
    if (ev) { S.sel = { kind: 'ev', id: ev.id, day: dayOf(ev.id) }; applySel(); emit('cal-select', { id: ev.id }); eventPop(ev, b); }
    return;
  }
  if ((b = hit('[data-pop]'))) { emit('cal-key', { action: b.dataset.pop, id: pop?.dataset.popId ?? null }); return; }
  if ((b = hit('[data-rsvp]'))) {
    const map: Record<string, Action> = { accepted: 'yes', declined: 'no', tentative: 'maybe' };
    emit('cal-key', { action: map[b.dataset.rsvp!], id: pop?.dataset.popId ?? null });
    return;
  }
  if ((b = hit('.cal-body [data-ev]'))) {
    const day = b.closest<HTMLElement>('[data-day]')?.dataset.day ?? dayOf(b.dataset.ev!);
    selectEv(b.dataset.ev!, day, true);
    return;
  }
  if ((b = hit('.cal-col[data-day]'))) {
    const r = b.getBoundingClientRect();
    const minutes = Math.min(1425, Math.max(0, Math.floor(((e.clientY - r.top) / r.height) * 1440 / 15) * 15));
    const day = b.dataset.day!;
    S.sel = { kind: 'slot', day, minutes };
    hidePop();
    render();
    emit('cal-slot', { day, minutes });
    return;
  }
  if ((b = hit('.cal-cell[data-day], [data-band-day]'))) {
    const day = b.dataset.day ?? b.dataset.bandDay!;
    hidePop();
    selectDay(day);
    emit('cal-slot', { day, minutes: null });
  }
}

function onDbl(e: MouseEvent): void {
  const cell = (e.target as Element).closest<HTMLElement>('.cal-cell[data-day]');
  if (cell && !(e.target as Element).closest('[data-ev], [data-more]')) { S.d = cell.dataset.day!; S.v = 'day'; S.sel = null; go(true); }
}

// ---------- mount ----------

function mount(section: HTMLElement): void {
  root = section;
  if (!section.querySelector('.cal-bar')) section.prepend(toolbar());
  body = section.querySelector<HTMLElement>('.cal-body');
  if (!body) {
    body = el('div', 'cal-body');
    section.append(body);
  }
  pop = section.querySelector<HTMLElement>('#cal-pop');
  if (!pop) {
    pop = el('div', 'cal-pop');
    pop.id = 'cal-pop';
    pop.setAttribute('popover', 'auto');
    pop.setAttribute('role', 'dialog');
    pop.setAttribute('aria-labelledby', 'cal-pop-title');
    section.append(pop);
  }
  if (!section.dataset.mounted) {
    section.dataset.mounted = '1';
    section.addEventListener('click', onClick);
    section.addEventListener('dblclick', onDbl);
    section.addEventListener('cal-changed', schedule);
  }
  const h = fromHash(location.hash);
  const dv = section.dataset.view as View | undefined;
  S.v = h?.v ?? (dv && VIEWS.includes(dv) ? dv : 'week');
  S.d = h?.d ?? (isDay(section.dataset.date) ? section.dataset.date : today());
  S.sel = null;
  S.loaded = '';
  // A server-rendered empty state (not configured / not connected) stands alone.
  if (section.querySelector(':scope > .empty')) { section.querySelector('.cal-bar')?.remove(); return; }
  go(true);
}

const shown = (): HTMLElement | null => {
  const s = document.getElementById('calendar');
  return s?.isConnected ? s : null;
};

/** Public: run a palette command, opening the calendar first when needed. */
export function calendarCommand(a: Action | 'connect' | 'disconnect'): void {
  if (a === 'connect') { location.assign('/calendar/connect'); return; }
  if (a === 'disconnect') {
    if (!confirm('Disconnect Google Calendar? Events stay in Google.')) return;
    void fetch('/calendar/disconnect', { method: 'POST', headers: { 'HX-Request': 'true' } }).then(() => location.reload());
    return;
  }
  if (shown()) { act(a); return; }
  location.hash = '#calendar';
  const once = () => { document.body.removeEventListener('cal-mounted', once); act(a); };
  document.body.addEventListener('cal-mounted', once);
}

export function initCalendar(): void {
  initCalendarKeys(act);
  const tryMount = () => {
    const s = shown();
    if (s && s !== root) { mount(s); document.body.dispatchEvent(new CustomEvent('cal-mounted')); }
    else if (s && !s.dataset.mounted) mount(s);
  };
  document.body.addEventListener('htmx:afterSwap', tryMount);
  document.body.addEventListener('htmx:load', tryMount);
  document.addEventListener('cal-open', onOpen);
  // Mail refreshes do not apply here (and would morph the grid away).
  document.addEventListener('list-stale', (e) => { if (shown()) e.stopPropagation(); }, true);
  const refresh = () => { if (shown() && document.visibilityState === 'visible') void store.refresh(); };
  addEventListener('focus', refresh);
  addEventListener('cal-remote', refresh);
  setInterval(refresh, 60_000);
  // Now-line and "today" move on.
  let day = today();
  setInterval(() => {
    if (!shown()) return;
    if (today() !== day) { day = today(); render(); return; }
    root?.querySelectorAll<HTMLElement>('.cal-now').forEach((n) => n.style.setProperty('--m', String(browserLocal(nowTs()).minutes)));
  }, 30_000);
  let rs = 0;
  addEventListener('resize', () => {
    clearTimeout(rs);
    rs = window.setTimeout(() => { if (shown()) { const v = viewFor(S.v); if (v !== S.v) go(); else render(); } }, 120);
  });
  tryMount();
}
