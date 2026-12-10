// Activity axis of the Projects view (`section.proj-tl`; projects chunk). Pure parts:
// project-axis-core.ts. One horizontal line, first mail at the left, today at the right; circles
// grow with the mail they hold (filled share = sent, ring = received). Hover / focus shows a
// tooltip; a click zooms into the circle's range (several levels, breadcrumb, "Zoom out", Esc)
// or, for a single mail, opens its thread.
import { action, decode, edgeLabels, fmtRange, layout, rootRange, ticks, tipText, zoomRange, type Cluster, type Pt, type Range } from './project-axis-core';
import { openThread } from './islands/actions';

interface State { pts: Pt[]; now: number; stack: Range[]; ro?: ResizeObserver; width: number }
const states = new WeakMap<HTMLElement, State>();

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls: string, text?: string): HTMLElementTagNameMap[K] => {
  const e = document.createElement(tag);
  e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
};

/** Draws every `section.proj-tl` under `root` that is not drawn yet. */
export function initAxis(root: ParentNode | null | undefined): void {
  root?.querySelectorAll<HTMLElement>('section.proj-tl[data-pts]').forEach((sec) => {
    if (states.has(sec)) return;
    const pts = decode(Number(sec.dataset.t0) || 0, sec.dataset.thr ?? '', sec.dataset.pts ?? '');
    if (!pts.length) return;
    const st: State = { pts, now: Math.floor(Date.now() / 1000), stack: [], width: 0 };
    st.stack.push(rootRange(pts, st.now));
    states.set(sec, st);
    const axis = sec.querySelector<HTMLElement>('.tl-axis');
    if (!axis) return;
    st.ro = new ResizeObserver(() => {
      if (!sec.isConnected) { st.ro?.disconnect(); return; }
      const w = Math.round(axis.clientWidth);
      if (w && w !== st.width) { st.width = w; draw(sec, st); }
    });
    st.ro.observe(axis);
    sec.addEventListener('keydown', (e) => onKey(e, sec, st));
  });
}

function zoom(sec: HTMLElement, st: State, depth: number, focusDot?: number): void {
  st.stack.length = Math.max(1, depth);
  draw(sec, st);
  const dots = sec.querySelectorAll<HTMLButtonElement>('.tl-dot');
  (dots[focusDot ?? 0] ?? sec.querySelector<HTMLButtonElement>('.tl-zoom button'))?.focus({ preventScroll: true });
}

function onKey(e: KeyboardEvent, sec: HTMLElement, st: State): void {
  const dot = (e.target as HTMLElement).closest<HTMLButtonElement>('.tl-dot');
  if (e.key === 'Escape' && st.stack.length > 1) {
    e.preventDefault();
    e.stopPropagation();
    zoom(sec, st, st.stack.length - 1);
  } else if (dot && (e.key === 'ArrowLeft' || e.key === 'ArrowRight')) {
    e.preventDefault();
    e.stopPropagation();
    const dots = [...sec.querySelectorAll<HTMLButtonElement>('.tl-dot')];
    const i = dots.indexOf(dot) + (e.key === 'ArrowRight' ? 1 : -1);
    dots[Math.max(0, Math.min(dots.length - 1, i))]?.focus();
  } else if (dot && (e.key === 'Enter' || e.key === ' ')) {
    e.stopPropagation(); // the button's click runs; list keys must not see it
  } else if (dot && e.key.length === 1) {
    e.stopPropagation(); // j / k / e ... are list keys: not while a circle has focus
  }
}

function draw(sec: HTMLElement, st: State): void {
  const axis = sec.querySelector<HTMLElement>('.tl-axis');
  const nav = sec.querySelector<HTMLElement>('.tl-zoom');
  if (!axis || !st.width) return;
  const r = st.stack[st.stack.length - 1];
  const isRoot = st.stack.length === 1;
  const cl = layout(st.pts, r, st.width);
  sec.dataset.depth = String(st.stack.length - 1);

  const kids: HTMLElement[] = [el('span', 'tl-line')];
  for (const t of ticks(r, st.width)) {
    const tk = el('span', 'tl-tick', t.label);
    tk.style.left = `${t.x}px`;
    tk.setAttribute('aria-hidden', 'true');
    kids.push(tk);
  }
  const [lt, rt] = edgeLabels(r, isRoot, st.now);
  const l = el('span', 'tl-edge l', lt);
  const rr = el('span', `tl-edge r${isRoot ? ' today' : ''}`, rt);
  kids.push(l, rr);
  if (isRoot) kids.push(el('span', 'tl-now'));
  const tip = el('div', 'tl-tip');
  tip.id = `tl-tip-${Math.random().toString(36).slice(2, 8)}`;
  tip.setAttribute('role', 'tooltip');
  tip.hidden = true;
  cl.forEach((c) => kids.push(dot(c, sec, st, tip)));
  kids.push(tip);
  axis.replaceChildren(...kids);

  if (nav) nav.replaceChildren(...crumbs(sec, st));
}

function dot(c: Cluster, sec: HTMLElement, st: State, tip: HTMLElement): HTMLButtonElement {
  const b = el('button', `tl-dot${c.sent && !c.recv ? ' all-sent' : ''}${!c.sent ? ' all-recv' : ''}`);
  b.type = 'button';
  b.style.left = `${c.x}px`;
  b.style.setProperty('--d', `${(2 * c.r).toFixed(1)}px`);
  b.style.setProperty('--s', `${Math.round((100 * c.sent) / c.n)}%`);
  const [count, when] = tipText(c, st.now);
  const act = action(c);
  b.setAttribute('aria-label', `${count}, ${when}. ${act === 'zoom' ? 'Zoom in' : 'Open thread'}`);
  b.dataset.n = String(c.n);
  if (act === 'open') b.dataset.thrid = c.thr;
  const show = () => {
    tip.replaceChildren(el('b', '', count), el('span', '', when), el('i', '', act === 'zoom' ? 'Click to zoom in' : 'Click to open'));
    tip.hidden = false;
    const w = st.width;
    tip.style.left = `${Math.max(4, Math.min(w - 4, c.x))}px`;
    tip.dataset.side = c.x < 90 ? 'l' : c.x > w - 90 ? 'r' : 'c';
    b.setAttribute('aria-describedby', tip.id);
  };
  const hide = () => { tip.hidden = true; b.removeAttribute('aria-describedby'); };
  b.addEventListener('pointerenter', show);
  b.addEventListener('pointerleave', () => { if (document.activeElement !== b) hide(); });
  b.addEventListener('focus', show);
  b.addEventListener('blur', hide);
  b.addEventListener('click', (e) => {
    e.preventDefault();
    if (act === 'open') { openThread(c.thr); return; }
    st.stack.push(zoomRange(c));
    zoom(sec, st, st.stack.length);
  });
  return b;
}

function crumbs(sec: HTMLElement, st: State): HTMLElement[] {
  if (st.stack.length === 1) return [];
  const out: HTMLElement[] = [];
  st.stack.forEach((r, i) => {
    const last = i === st.stack.length - 1;
    const label = i === 0 ? 'All' : fmtRange(r.from, r.to, st.now);
    if (i) out.push(el('span', 'tl-sep', '›'));
    if (last) {
      const s = el('span', 'tl-crumb', label);
      s.setAttribute('aria-current', 'true');
      out.push(s);
    } else {
      const b = el('button', 'tl-crumb', label);
      b.type = 'button';
      b.addEventListener('click', () => zoom(sec, st, i + 1));
      out.push(b);
    }
  });
  const back = el('button', 'tl-out');
  back.type = 'button';
  back.append('Zoom out ', el('kbd', '', 'Esc'));
  back.setAttribute('aria-label', 'Zoom out (Esc)');
  back.addEventListener('click', () => zoom(sec, st, st.stack.length - 1));
  out.push(back);
  return out;
}
