// List paging (v20 D4). The server ends a list with `li.more[hx-trigger=revealed]`; htmx loads the
// next page when it scrolls into view. Here: keep the loaded size across refreshes, restore list
// state after a page lands, and `Shift G` = jump to the end (loads every remaining page first).
import htmx from 'htmx.org';
import { removedSinceRefresh, resetRemoved, restore, rows, setCursor } from './list';
import { nextOffset, offsetOf, withLimit, withOffset } from './more-core';

const PAGE = 100;
const typing = (t: EventTarget | null): boolean => t instanceof HTMLElement && (t.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName));
const tail = (): HTMLElement | null => document.querySelector<HTMLElement>('#threads > li.more');

/** Raw rows loaded so far: the next tail's offset, else what the list was refreshed with. */
function loaded(): number {
  const t = tail();
  return t ? Number(t.dataset.next) || 0 : Number(document.getElementById('threads')?.dataset.loaded) || 0;
}

async function loadAll(): Promise<void> {
  for (let t = tail(), guard = 0; t && guard < 100; t = tail(), guard++) {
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
    const off = offsetOf(d.path);
    if (off !== null) {
      // A tail: rows removed by own actions since the refresh are gone on the server too (C3).
      if (!tailUrl(d.elt)) return;
      // `/zen` tails page each group on its own; one page-wide count would shift them (review).
      if (d.path.startsWith('/zen')) return;
      const n = removedSinceRefresh();
      if (n) { d.path = withOffset(d.path, nextOffset(off, n)); resetRemoved(); }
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
  document.body.addEventListener('htmx:afterSwap', (e) => {
    const d = (e as CustomEvent).detail as { requestConfig?: { path?: string }; target?: Element };
    if (d.target?.id === 'list') { resetRemoved(); return; }
    const off = offsetOf(d.requestConfig?.path ?? '');
    const ul = document.getElementById('threads');
    if (off === null || !ul) return;
    ul.dataset.loaded = String(off + PAGE);
    restore(false);
  });
  document.addEventListener('keydown', (e) => {
    if (e.key !== 'G' || e.ctrlKey || e.metaKey || e.altKey || typing(e.target)) return;
    if (document.getElementById('app')?.classList.contains('has-pane') || document.querySelector('dialog[open], .palette')) return;
    if (!document.getElementById('threads')) return;
    e.preventDefault();
    void loadAll().then(() => {
      const r = rows();
      setCursor(r[r.length - 1] ?? null);
    });
  });
}
