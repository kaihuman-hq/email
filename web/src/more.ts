// List paging (v20 D4). The server ends a list with `li.more[hx-trigger=revealed]`; htmx loads the
// next page when it scrolls into view. Here: keep the loaded size across refreshes, restore list
// state after a page lands, and `Shift G` = jump to the end (loads every remaining page first).
import htmx from 'htmx.org';
import { restore, rows, setCursor } from './list';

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
  document.body.addEventListener('htmx:beforeRequest', (e) => {
    const el = (e as CustomEvent).detail?.elt as HTMLElement | undefined;
    if (!el?.classList.contains('more')) return;
    if (el.dataset.busy) e.preventDefault();
    else el.dataset.busy = '1';
  });
  // A refresh (`list-stale`) re-fetches the first page: ask for as many rows as are on screen, so
  // the morph does not cut pages that scrolling loaded.
  document.body.addEventListener('htmx:configRequest', (e) => {
    const d = (e as CustomEvent).detail as { target?: Element; path: string; verb: string; parameters: Record<string, unknown> };
    if (d.verb !== 'get' || d.target?.id !== 'list' || /[?&]offset=/.test(d.path)) return;
    const n = loaded();
    if (n > PAGE) d.parameters['limit'] = n;
  });
  document.body.addEventListener('htmx:afterSwap', (e) => {
    const d = (e as CustomEvent).detail as { requestConfig?: { path?: string }; elt?: Element };
    const m = /[?&]offset=(\d+)/.exec(d.requestConfig?.path ?? '');
    const ul = document.getElementById('threads');
    if (!m || !ul) return;
    ul.dataset.loaded = String(Number(m[1]) + PAGE);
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
