// Quick filters: the chip row is server-rendered (`nav.filters`, chips toggle `?f=` on the list
// URL). Here: the `f` chord (f then u/r/a/k/o/t/n, x or 0 clears), per-view memory of the last
// filters (a view opened without `f` gets them back) and the address bar (`#feed?f=unread`), so
// reload and bookmarks restore view + filters.

import { KEYMAP, remap } from './keymap.ts';
import { translateKey } from './keymap-core.ts';

// Search results add m (from me), 7 / 3 (last 7 / 30 days), s (cycle sort: Best / Newest / Oldest), i (where: picker), g (search Gmail instead).
const CHORD: Record<string, string> = { u: 'unread', r: 'read', a: 'attach', k: 'known', o: 'old', t: 'day', n: 'needs', x: 'clear', '0': 'clear', m: 'me', '7': '7d', '3': '30d', s: 'sort', i: 'in', g: 'gmail' };
const ARMED_MS = 1500;
const STORE = 'list-filters';

const parse = (url: string): URL => new URL(url, location.origin);

/** List URL without its `f` parameter (sidebar highlighting, memory key). */
export function withoutF(url: string): string {
  const u = parse(url);
  u.searchParams.delete('f');
  return u.pathname + u.search;
}

/** The view a list URL shows: a label view per label; search as one view however the query changes. */
function viewKey(url: string): string {
  const u = parse(url);
  if (u.pathname === '/view/label') return `/view/label?label=${u.searchParams.get('label') ?? ''}`;
  return u.pathname;
}

function memory(): Record<string, string> {
  try { return JSON.parse(sessionStorage.getItem(STORE) ?? '{}') as Record<string, string>; } catch { return {}; }
}

/** Remember the filters of the list just shown (empty = none). */
export function remember(url: string): void {
  if (viewKey(url) === '/search') return; // search filters live in the query text
  const m = memory();
  m[viewKey(url)] = parse(url).searchParams.get('f') ?? '';
  try { sessionStorage.setItem(STORE, JSON.stringify(m)); } catch { /* private mode: memory off */ }
}

// List URL ↔ address-bar hash. `#feed`, `#needs-you`, `#set-aside`, `#snoozed`, `#todos`, `#dev`, `#label?label=Work`, `#search?q=x`, `#spam`;
// any query (`f`, `label`, `q`) rides along.
const NAMED: Record<string, string> = { '/overview': 'overview', '/home': 'home', '/today': 'today', '/zen': 'zen', '/view/needs-action': 'needs-you', '/view/label': 'label', '/search': 'search', '/spam': 'spam', '/view/set-aside': 'set-aside', '/view/snoozed': 'snoozed', '/dev': 'dev', '/categories': 'categories', '/view/todos': 'todos', '/view/proposed': 'proposed', '/calendar': 'calendar', '/settings': 'settings', '/projects': 'projects', '/sweep': 'sweep' };

export function toHash(url: string): string | null {
  const u = parse(url);
  const name = u.pathname.startsWith('/containers/') ? u.pathname.slice('/containers/'.length) : NAMED[u.pathname];
  // Keep `f=unread,attach` readable (htmx encodes the comma).
  return name ? `#${name}${u.search.replace(/%2C/gi, ',')}` : null;
}

export function fromHash(hash: string): string | null {
  const m = /^#([a-z-]+)(\?.*)?$/.exec(hash);
  if (!m) return null;
  const [, name, query = ''] = m;
  const path = Object.entries(NAMED).find(([, n]) => n === name)?.[0]
    ?? (/^(screener|needs-answer|waiting|feed|paper-trail|done)$/.test(name!) ? `/containers/${name}` : null);
  if (!path || (path === '/view/label' && !query.includes('label='))) return null;
  return path + query;
}

let armTimer: ReturnType<typeof setTimeout> | undefined;
let lastG = 0; // `g` then `f` goes to the Feed (islands/keys.ts): it must not arm the chord
const chips = () => document.querySelector<HTMLElement>('#list nav.filters');
const typing = (t: EventTarget | null): boolean => {
  const el = t as HTMLElement | null;
  return !!el && (/^(INPUT|TEXTAREA|SELECT)$/.test(el.tagName) || el.isContentEditable);
};

function disarm(): void {
  clearTimeout(armTimer);
  armTimer = undefined;
  chips()?.classList.remove('armed');
}

export function initFilters(): void {
  // A view opened without `f` (sidebar, palette, leaving search) gets its last filters back.
  // Requests from inside the list (chips, Clear) say exactly what they want.
  document.body.addEventListener('htmx:configRequest', (e) => {
    const d = (e as CustomEvent).detail as { elt: Element; target?: Element; path: string; verb: string; parameters: Record<string, string> };
    if (d.verb !== 'get' || d.target?.id !== 'list' || d.elt.closest('#list')) return;
    // `parameters` is htmx's FormData proxy: `in` and assignment work on it.
    if (parse(d.path).searchParams.has('f') || 'f' in d.parameters || viewKey(d.path) === '/search') return;
    // The search box sends `q` as a parameter: search is keyed by its path.
    const f = memory()[viewKey(d.path)];
    if (f) d.parameters.f = f;
  });

  // Chord: `f` arms the chip row for 1.5 s; the next key picks a chip. Capture phase, so the
  // second key never reaches the single-key shortcuts.
  document.addEventListener('keydown', (e) => {
    if (e.metaKey || e.ctrlKey || e.altKey || typing(e.target)) return;
    const afterG = Date.now() - lastG < ARMED_MS;
    if (e.key !== 'Shift') lastG = e.key === 'g' && armTimer === undefined ? Date.now() : 0;
    if (armTimer !== undefined) {
      if (e.key === 'Shift') return;
      e.preventDefault();
      e.stopImmediatePropagation();
      const key = translateKey(e.key, remap(), KEYMAP, 'f'); // remap: a target acts as the original, a freed original is dead
      const token = key === 'dead' ? undefined : CHORD[key];
      disarm();
      const el = token ? (token === 'gmail' ? document.querySelector<HTMLElement>('#list button.gmail-search') : chips()?.querySelector<HTMLElement>(`[data-f="${token}"]`)) : null;
      if (el instanceof HTMLSelectElement) {
        el.focus();
        try { el.showPicker(); } catch { /* focus is enough: arrows change it */ }
      } else el?.click();
      return;
    }
    if (e.key !== 'f' || afterG || document.querySelector('dialog[open], .palette-backdrop:not([hidden])')) return;
    if (document.getElementById('app')?.classList.contains('has-pane')) return;
    const row = chips();
    if (!row) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    row.classList.add('armed');
    armTimer = setTimeout(disarm, ARMED_MS);
  }, true);
}
