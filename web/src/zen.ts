// Zen mode: only the conversations, keyboard first. `Shift Z` = the current list; `g z` = every
// open conversation but Done (`/zen`, server: web/zen.rs). Chrome is hidden by `#app.zen`
// (zen.css); keys and actions are the list's own. Space / `v` peek (the preview pane, zen only),
// Esc steps back: reader, picks, peek, then zen itself. The hash keeps it: `#zen` (everything) or
// `#zen-<view>` (`#zen-feed?f=unread`).
import { goList } from './islands/actions';
import { cursor } from './list';
import { showPreview } from './view';

const ALL = '/zen';
const isAllHash = (h: string): boolean => /^#zen(\?|$)/.test(h);
let on = false;
let back = '';

const app = () => document.getElementById('app');
const list = () => document.getElementById('list');
export const zenOn = (): boolean => on;
export const peeking = (): boolean => !!app()?.classList.contains('zen-peek');

/** Hash without the zen prefix (pure). */
const strip = (h: string): string => (h.startsWith('#zen-') ? `#${h.slice(5)}` : h);

/** Read the zen flag from an address-bar hash; returns the plain list hash for `fromHash`. */
export function zenFromHash(hash: string): string {
  on = hash.startsWith('#zen-') || isAllHash(hash);
  paint();
  return strip(hash);
}

/** The list hash as the address bar should show it (zen prefix while on). */
export function zenHash(hash: string | null): string | null {
  if (!hash || !on || isAllHash(hash)) return hash;
  return `#zen-${hash.slice(1)}`;
}

function setHash(): void {
  const h = zenHash(strip(location.hash));
  if (h && h !== location.hash) history.replaceState(history.state, '', location.pathname + location.search + h);
}

/** `all`: every container but Done; else the current list. */
export function enterZen(all: boolean): void {
  if (!all && on) return;
  on = true;
  // fix2: focus leaves the old rows while styles are clean; removing a focused list after the
  // chrome class change forced a layout of every old row in zen style (~50 ms at 4x CPU).
  if (all && list()?.contains(document.activeElement)) (document.activeElement as HTMLElement).blur();
  paint();
  if (all) {
    if (!isAllHash(location.hash)) back = listUrl();
    goList(ALL);
  } else setHash();
}

export function exitZen(): void {
  if (!on) return;
  on = false;
  app()?.classList.remove('zen-peek');
  paint();
  if (isAllHash(location.hash)) goList(back || '/containers/needs-answer');
  else setHash();
}

export const toggleZen = (): void => (on ? exitZen() : enterZen(false));

export function togglePeek(): void {
  const a = app();
  if (!a) return;
  a.classList.toggle('zen-peek');
  if (peeking()) showPreview(cursor());
}

// The list URL the hash names (to come back to after `/zen`).
function listUrl(): string {
  const m = /^#([a-z-]+)(\?.*)?$/.exec(strip(location.hash));
  if (!m) return '';
  const [, name, q = ''] = m;
  if (/^(screener|needs-answer|waiting|feed|paper-trail|done)$/.test(name!)) return `/containers/${name}${q}`;
  const named: Record<string, string> = { overview: '/overview', 'needs-you': '/view/needs-action', label: '/view/label', spam: '/spam' };
  return named[name!] ? named[name!] + q : '';
}

// Zen bar (view name, "n left", key hints) and the calm done state.
function bar(): HTMLElement {
  let b = document.getElementById('zen-bar');
  if (b) return b;
  b = document.createElement('div');
  b.id = 'zen-bar';
  b.setAttribute('role', 'status');
  b.innerHTML = '<strong class="zen-view"></strong><span class="zen-left" aria-live="polite"></span><span class="zen-keys">'
    + '<span><kbd>j</kbd><kbd>k</kbd> move</span><span><kbd>Space</kbd> peek</span><span><kbd>↵</kbd> open</span>'
    + '<span><kbd>e</kbd> done</span><span><kbd>#</kbd> delete</span><span><kbd>m</kbd> move</span><span><kbd>h</kbd> snooze</span>'
    + '<span><kbd>Esc</kbd> leave zen</span></span>';
  document.getElementById('main')?.prepend(b);
  const d = document.createElement('div');
  d.className = 'zen-done';
  d.hidden = true;
  d.innerHTML = '<span class="zen-done-ring" aria-hidden="true"></span><p class="zen-done-title">Nothing left here.</p>'
    + '<p class="muted">Breathe. <kbd>Esc</kbd> leaves zen, <kbd>g</kbd> <kbd>z</kbd> shows everything but Done.</p>';
  document.getElementById('main')?.append(d);
  return b;
}

const left = (): number =>
  [...(list()?.querySelectorAll<HTMLElement>('.thread-row[data-thrid]') ?? [])].filter((r) => !r.closest('.leaving') && !r.classList.contains('stack-head')).length;

let raf = 0;
function count(): void {
  if (!on || raf) return;
  raf = requestAnimationFrame(() => {
    raf = 0;
    const b = bar();
    const n = left();
    const view = list()?.querySelector('.list-head h1')?.firstChild?.textContent?.trim() ?? '';
    b.querySelector('.zen-view')!.textContent = view ? `Zen · ${view}` : 'Zen';
    b.querySelector('.zen-left')!.textContent = n ? `${n} left` : 'all clear';
    const done = document.querySelector<HTMLElement>('.zen-done');
    if (done) done.hidden = n > 0;
  });
}

function paint(): void {
  const a = app();
  if (!a) return;
  a.classList.toggle('zen', on);
  if (!on) a.classList.remove('zen-peek');
  if (on) count();
}

export function initZen(): void {
  paint();
  const l = list();
  if (l) new MutationObserver(count).observe(l, { childList: true, subtree: true, attributes: true, attributeFilter: ['class'] });
  document.body.addEventListener('htmx:afterSwap', count);
}
