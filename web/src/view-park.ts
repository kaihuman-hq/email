// Kept views (native-feel): leaving a list view keeps its element in the page, hidden with
// `content-visibility: hidden` (the browser keeps its style and layout and skips it), and going
// back shows the same element again: no parse, no htmx processing, no new style for its rows.
// The view's answer from the server then morphs into it, as with a painted copy (`main.ts`).
//
// Only one element is `#list` (and its `ul#threads`, row ids): kept ones drop their ids, so every
// `#list …` query in the app sees the current view only. CSS selects `.list-view` / `.threads`
// (see `docs/notes/speed.md`), so the id swap restyles nothing.
import { views } from './view-park-hook';
import { lists } from './list-cache';
import htmx from 'htmx.org';
import { drawLater } from './later';
import { keepable, KEEP_MAX, toBuild } from './view-park-core';

const kept = new Map<string, HTMLElement>(); // view URL -> kept element, oldest first
/** The HTML a kept element shows: the view's last answer when it was left, or what it was built from. */
const shows = new WeakMap<HTMLElement, string>();


function hide(el: HTMLElement): void {
  el.removeAttribute('id');
  el.classList.add('kept');
  el.removeAttribute('inert');
  // Its rows share ids with other views (`t-…`, `s-…`): only the view on screen may hold them.
  for (const n of el.querySelectorAll<HTMLElement>('[id]')) { n.dataset.keptId = n.id; n.removeAttribute('id'); }
}

function show(el: HTMLElement): void {
  for (const n of el.querySelectorAll<HTMLElement>('[data-kept-id]')) { n.id = n.dataset.keptId!; delete n.dataset.keptId; }
  el.id = 'list';
  el.classList.remove('kept');
}

/** Drop a kept view for good (islands inside get their dispose event, as in `dropRows`). */
function drop(el: HTMLElement): void {
  el.querySelectorAll('[data-island]').forEach((i) => i.dispatchEvent(new CustomEvent('htmx:beforeCleanupElement')));
  el.remove();
}

function keep(from: string, el: HTMLElement): void {
  kept.get(from)?.remove();
  kept.delete(from);
  if (!keepable(from) || !el.firstElementChild) { drop(el); return; }
  // `lists` holds the last answer of the view on screen; an own action there dropped it (unknown).
  shows.set(el, lists.get(from) ?? '');
  hide(el);
  kept.set(from, el);
  while (kept.size > KEEP_MAX) {
    const [url, old] = kept.entries().next().value as [string, HTMLElement];
    kept.delete(url);
    drop(old);
  }
}

export function initViewPark(): void {
  views.leave = (from) => {
    const cur = document.getElementById('list');
    if (!cur || !keepable(from)) return null;
    const next = cur.cloneNode(false) as HTMLElement;
    // The page's first `#list` loads its view on `load`: a copy must never fire that again. Not
    // removed: without `hx-trigger` htmx would fetch on every click into it (default `click`).
    next.setAttribute('hx-trigger', 'boot-painted');
    next.removeAttribute('inert');
    cur.before(next);
    keep(from, cur);
    return next;
  };
  views.take = (from, url) => {
    const el = kept.get(url);
    // Only while the copy of the view is still trusted: an own action there dropped it.
    if (!el || lists.get(url) === undefined) { if (el) { kept.delete(url); drop(el); } return null; }
    const cur = document.getElementById('list');
    if (!cur) return null;
    kept.delete(url);
    if (cur.hasAttribute('inert')) el.setAttribute('inert', '');
    keep(from, cur);
    show(el);
    return shows.get(el) ?? '';
  };
  // A view fetched ahead (`view-prefetch.ts`) is built now, while the owner reads, into a kept
  // element: htmx swaps it in (islands mount, times are localized), its ids are moved out at once,
  // and it is drawn one frame under the view on screen (`.warming`) so its style and layout are
  // cached; then it is hidden like any kept view. Its first visit then costs what a return costs.
  views.build = (url, html) => {
    const cur = document.getElementById('list');
    if (!cur || !toBuild(url, views.now, kept)) return;
    const el = cur.cloneNode(false) as HTMLElement;
    el.removeAttribute('id');
    el.removeAttribute('inert');
    el.setAttribute('hx-trigger', 'boot-painted');
    el.classList.add('warming');
    cur.after(el);
    htmx.swap(el, html, { swapStyle: 'innerHTML' } as never, { eventInfo: { target: el, elt: el } } as never);
    shows.set(el, html);
    // A list's rows after the fold are drawn too (before `hide`: they carry ids); Overview cards
    // keep theirs until a card needs them (`later.ts`).
    if (!el.querySelector('.quad')) drawLater(el);
    hide(el);
    kept.set(url, el);
    while (kept.size > KEEP_MAX) {
      const [u, old] = kept.entries().next().value as [string, HTMLElement];
      kept.delete(u);
      drop(old);
    }
    requestAnimationFrame(() => requestAnimationFrame(() => el.classList.remove('warming')));
  };
  // A late answer for a list request that started before its element was kept: it belongs on
  // the current `#list` when it is for the view on screen, else nowhere.
  document.addEventListener('htmx:beforeSwap', (e) => {
    const d = (e as CustomEvent).detail as { target?: Element; shouldSwap?: boolean; pathInfo?: { requestPath: string; finalRequestPath?: string } };
    const t = d.target;
    if (!(t instanceof HTMLElement) || !t.classList.contains('kept') || ![...kept.values()].includes(t)) return;
    const url = d.pathInfo?.finalRequestPath ?? d.pathInfo?.requestPath ?? '';
    const cur = document.getElementById('list');
    if (cur && url && url === views.now) (d as { target?: Element }).target = cur;
    else d.shouldSwap = false;
  }, true);
}
