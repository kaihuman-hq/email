// List paging (v20 D4). The server ends a list with `li.more[hx-trigger=revealed]`; htmx loads the
// next page when it scrolls into view. Here: keep the loaded size across refreshes, restore list
// state after a page lands, and `Shift G` = jump to the end (loads every remaining page first).
import htmx from 'htmx.org';
import { removedIds, removedSinceRefresh, resetRemoved, restore, rows, setCursor } from './list';
import { KEYMAP, remap } from './keymap';
import { chordTracker, translateKey } from './keymap-core';
import { freshRows, isTail, keyset, loadedBy, nextOffset, offsetOf, withLimit, withOffset } from './more-core';

const PAGE = 100;
const typing = (t: EventTarget | null): boolean => t instanceof HTMLElement && (t.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName));
const tail = (): HTMLElement | null => document.querySelector<HTMLElement>('#threads > li.more');
/** First tail anywhere in the list: zen groups keep theirs inside the group (fix WP-1). */
const anyTail = (): HTMLElement | null => document.querySelector<HTMLElement>('#threads li.more');

/** Raw rows loaded so far: the next tail's offset, else what the list was refreshed with. */
function loaded(): number {
  const t = tail();
  return t ? Number(t.dataset.next) || 0 : Number(document.getElementById('threads')?.dataset.loaded) || 0;
}

async function loadAll(): Promise<void> {
  for (let t = anyTail(), guard = 0; t && guard < 100; t = anyTail(), guard++) {
    const url = t.getAttribute('hx-get');
    if (!url) break;
    await htmx.ajax('get', url, { source: t, target: t, swap: 'outerHTML' });
  }
}

// htmx's own `revealed` listens to window scroll; the list scrolls inside `#list`, so an observer
// fires the event instead. One request per tail (`busy`).
const seen = new WeakSet<Element>();
function watchTails(io: IntersectionObserver): void {
  document.querySelectorAll('#threads > li.more').forEach((t) => {
    if (seen.has(t)) return;
    seen.add(t);
    io.observe(t);
  });
}

/** Removals already subtracted from an earlier offset tail since the last refresh. */
let consumed = 0;

export function initMore(): void {
  const io = new IntersectionObserver(
    (es) => es.forEach((e) => {
      if (!e.isIntersecting) return;
      io.unobserve(e.target);
      htmx.trigger(e.target as HTMLElement, 'revealed');
    }),
    { root: document.getElementById('list'), rootMargin: '600px 0px' },
  );
  new MutationObserver(() => watchTails(io)).observe(document.body, { childList: true, subtree: true });
  watchTails(io);
  // One request per tail. The mark lives here, not on the element: a refresh morph strips
  // attributes the server did not render (v23 C2: `data-busy` was lost, the tail loaded twice).
  const inflight = new Set<string>();
  const asked = new WeakMap<Element, string>();
  const tailUrl = (el: Element | undefined | null): string | null =>
    (el instanceof HTMLElement && el.classList.contains('more') && el.getAttribute('hx-get')) || null;
  document.body.addEventListener('htmx:beforeRequest', (e) => {
    const url = tailUrl((e as CustomEvent).detail?.elt);
    if (!url) return;
    if (inflight.has(url)) e.preventDefault();
    else { inflight.add(url); asked.set((e as CustomEvent).detail.elt, url); }
  });
  document.body.addEventListener('htmx:afterRequest', (e) => {
    const url = tailUrl((e as CustomEvent).detail?.elt);
    if (url) setTimeout(() => inflight.delete(url), 0);
  });
  document.body.addEventListener('htmx:configRequest', (e) => {
    const d = (e as CustomEvent).detail as { target?: Element; elt?: Element; path: string; verb: string; parameters: Record<string, unknown> };
    if (d.verb !== 'get') return;
    if (isTail(d.path)) {
      // Keyset tails (`after=`, fix WP-1) start after the last row seen: nothing to correct.
      // Search snapshot tails (`snap=`, fix2) do not shift either. Offset tails (old pages):
      // step back by the rows removed since the refresh so
      // none is skipped; `beforeSwap` drops the rows that then come again (C3).
      const off = offsetOf(d.path);
      if (keyset(d.path) || off === null || !tailUrl(d.elt) || d.path.startsWith('/zen')) return;
      const n = removedSinceRefresh() - consumed;
      if (n > 0) { d.path = withOffset(d.path, nextOffset(off, n)); consumed += n; }
      return;
    }
    // A refresh (`list-stale`) re-fetches the first page: ask for as many rows as are on screen, so
    // the morph does not cut pages that scrolling loaded. Exactly one `limit` (C1).
    if (d.target?.id !== 'list') return;
    delete d.parameters['limit'];
    const n = loaded();
    if (n > PAGE || /[?&]limit=/.test(d.path)) d.path = withLimit(d.path, n > PAGE ? n : 0);
  });
  // A late tail answer is dropped when a refresh replaced its tail meanwhile (the refresh already
  // holds those rows); the new tail is watched again.
  document.body.addEventListener('htmx:beforeSwap', (e) => {
    const d = (e as CustomEvent).detail as { elt?: Element; shouldSwap: boolean };
    const el = d.elt;
    if (!el || !asked.has(el)) return;
    const url = asked.get(el);
    asked.delete(el);
    if (el.isConnected && tailUrl(el) === url) return;
    d.shouldSwap = false;
    if (el.isConnected) { seen.delete(el); watchTails(io); }
  });
  // Offset tails and search snapshot tails: drop rows already on screen or removed by own actions
  // (fix WP-1). A snapshot tail repeats nothing while its snapshot lives; after a restart or the
  // 30 min expiry the server ranks again, and this keeps that from showing a row twice (fix2).
  document.body.addEventListener('htmx:beforeSwap', (e) => {
    const d = (e as CustomEvent).detail as { elt?: Element; shouldSwap: boolean; serverResponse?: string; requestConfig?: { path?: string } };
    const path = d.requestConfig?.path ?? '';
    const dedup = /[?&]snap=/.test(path) || (!keyset(path) && offsetOf(path) !== null);
    if (!d.shouldSwap || !tailUrl(d.elt) || !dedup || typeof d.serverResponse !== 'string') return;
    const tpl = document.createElement('template');
    tpl.innerHTML = d.serverResponse;
    const row = (c: Element): HTMLElement | null => (c.matches('[data-thrid]') ? c as HTMLElement : c.querySelector<HTMLElement>('[data-thrid]'));
    const items = [...tpl.content.children].filter((c): c is HTMLElement => c instanceof HTMLElement && !!row(c));
    const ids = items.map((li) => row(li)!.dataset.thrid!);
    const onScreen = new Set([...document.querySelectorAll<HTMLElement>('#threads [data-thrid]')].map((r) => r.dataset.thrid!));
    removedIds().forEach((id) => onScreen.add(id));
    const keep = freshRows(ids, onScreen);
    if (keep.every(Boolean)) return;
    items.forEach((li, i) => { if (!keep[i]) li.remove(); });
    d.serverResponse = tpl.innerHTML;
  });
  document.body.addEventListener('htmx:afterSwap', (e) => {
    const d = (e as CustomEvent).detail as { requestConfig?: { path?: string }; target?: Element };
    if (d.target?.id === 'list') { resetRemoved(); consumed = 0; return; }
    const n = loadedBy(d.requestConfig?.path ?? '', PAGE);
    const ul = document.getElementById('threads');
    if (n === null || !ul) return;
    // Zen tails page one group: the page-wide size stays (it drives the list refresh `limit`).
    if (!(d.requestConfig?.path ?? '').startsWith('/zen')) ul.dataset.loaded = String(n);
    restore(false);
  });
  const chord = chordTracker();
  document.addEventListener('keydown', (e) => {
    if (e.ctrlKey || e.metaKey || e.altKey || typing(e.target)) return;
    if (chord.step(e.key, Date.now())) return; // second key of `g x` / `* x` is not ours
    if (translateKey(e.key, remap(), KEYMAP) !== 'G') return; // Shift G, remappable (row list:Shift G)
    if (document.getElementById('app')?.classList.contains('has-pane') || document.querySelector('dialog[open], .palette')) return;
    if (!document.getElementById('threads')) return;
    e.preventDefault();
    void loadAll().then(() => {
      const r = rows();
      setCursor(r[r.length - 1] ?? null);
    });
  });
}
