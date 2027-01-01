// Package notes: cascivo docs (using-htmx-solid.md) name `@cascivo/css` for markup; per the brief we
// use @cascivo/themes (light-dark.css) + @cascivo/elements (htmx glue only; elements.css dropped in v24, no cv-* element is used) only.
import '@cascivo/themes/light-dark.css';
import './app.css';
import './motion.css';
import './brand.css';
import './state.css';
import './compose-extra.css';
import './reply.css';
import './github-export.css';
import './zen.css';
import './search.css';
import './notify.css';
import './categories.css';
import './zero.css';
import './proposals.css';
import './attachments.css';
import './invite-rows.css';
import './security.css';
import './agents.css';
import './v20-d.css';
import './v20-e.css';
import './v20-b.css';
import './v20-c.css';
import './v21-e.css';
import './v21-b.css';
import './home.css';
import './sweep.css';
import './v21-d.css';
import './v21-a.css';
// Brand desktop chrome (sidebar, list head, palette, rail, hint bar): after app.css, overrides it.
import './chrome.css';
import './reader.css';
import './compose-head.css';
import './forced-colors.css';
import './native.css';
import { drawAfterPaint, initLater } from './later';
import { views } from './view-park-hook';
import htmx from 'htmx.org';
document.addEventListener('click', (e) => {
  const b = (e.target as Element).closest<HTMLElement>('.codeblock [data-copy]');
  if (b) { e.preventDefault(); void import('./copy').then((m) => m.copyFrom(b)); }
});
import { install as installCascivoHtmx } from '@cascivo/elements/htmx';
import { mountIslands } from './islands/mount';
import { initRsvpRows } from './islands/rsvp-rows';
import { initHelp } from './help';
import { initLiveUpdates } from './live';
import { initImages, loadVisibleImages } from './images';
import { initTheme, initBarMenu } from './theme';
import { localizeTimes } from './time';
import { autoLoadImages, sizeFrames } from './images';
import { archive, closeReader, disarmAdvance, kaihuman, wantThread, wantedThread, markStackRead, moveTo, openRow, openThread, trash, waiting } from './islands/actions';
import { ownStep, paneShown, viewHash, type PaneState } from './nav-history';
import { syncTitle } from './title';
import { cacheable, lists, shown } from './list-cache.ts';
import { threadIdOf, threads } from './thread-cache.ts';
import { initPrefetch } from './prefetch';
import { deleteIn } from './islands/delete-after-lazy';
import { bulkAll, exportSelected, exportSelectedToGithub, loadBulk, markRead, reportSpam } from './islands/bulk-lazy';
import { clearPicks, isHead, pickAll, restore, atTop, setCursor, stackOf, toggleStack, togglePick } from './list';
import { initView } from './view';
import { initShellGuard } from './guard';
import { fromHash, initFilters, remember, toHash, withoutF } from './filters';
import { bootText, sameList, type Boot } from './boot-core';

// No hx-on / hx-vars JS is used; CSP has no 'unsafe-eval', so keep htmx from trying.
htmx.config.allowEval = false;
import { initScreener } from './screener';
import { initSettings } from './settings';
import { initSent } from './sent';
import { initProgress } from './progress';
import { initMotion, refresh, wasMorph } from './motion';
import { keepRows, sameView } from './list-error-core';
import { initExport } from './export-entry';
import { initGithubExport } from './github-lazy';
import { initRules } from './rules';
import { initOverview, overviewFirst } from './overview';
import { initToday } from './today';
import { initZen, zenFromHash, zenHash } from './zen';
import { initSearch } from './search';
import { initCategories } from './categories';
import { initProjects, openProjectPicker } from './projects-entry';
import { initFold } from './fold';
import { initRowActions } from './row-actions';
import { initTouch } from './touch';
import { initMore } from './more';
import { initCalendar } from './calendar/view';
import { afterFirstList } from './after-paint';
import './v22-a.css';
import './views.css';

(window as unknown as { htmx: typeof htmx }).htmx = htmx;
// cascivo moves focus into any settled swap when focus is on <body>; a background fragment
// (agenda, sidebar, slots) must not take it, or Enter follows its first link (v20 merge fix).
// Capture runs before cascivo's listener: the list gets the focus back instead.
document.addEventListener('htmx:afterSettle', (e) => {
  const a = document.activeElement;
  if (a && a !== document.body) return;
  const t = (e as CustomEvent).detail?.target as Element | undefined;
  if (!t || t.closest('#list, #pane, dialog, .palette, #compose, main.pane-page')) return;
  document.getElementById('threads')?.focus({ preventScroll: true });
}, true);
installCascivoHtmx();
// A swapped list keeps the keyboard: without this, cascivo's focus fallback (focus lost to <body> after a
// swap) puts it on the first control in the list, e.g. the Screener's "Allow into" select, where list
// keys do not work. Capture phase: runs before cascivo's own afterSettle listener.
document.addEventListener('htmx:afterSettle', (e) => {
  const t = (e as CustomEvent<{ target?: Element }>).detail?.target;
  const a = document.activeElement;
  if (t?.id === 'list' && (!a || a === document.body)) document.getElementById('threads')?.focus({ preventScroll: true });
}, true);
initMotion();
initLater();
initRowActions();
initTouch();
initExport();
initGithubExport();
initRules();
initSearch();
initCategories();
initProjects();
// v22: not needed for the first rows; started once they are painted (`after-paint.ts`).
// fix3 round: notify and the inbox-zero game start after the first rows anyway, so they are chunks
// (app.js stays under its 250 KB budget); a tab open across a deploy keeps working without them.
afterFirstList(() => {
  void import('./late').then((m) => m.initLate(), () => undefined);
  setTimeout(() => void loadBulk().catch(() => undefined), 1500);
});

document.body.addEventListener('htmx:responseError', (e) => {
  const xhr = (e as CustomEvent).detail?.xhr as XMLHttpRequest | undefined;
  if (xhr?.status === 401) location.href = '/login';
});

// The address bar names the list view and its filters (`#feed?f=unread`): restore it on load.
initSettings(); // before the hash is read: the start view may set it
const hashList = fromHash(zenFromHash(location.hash));
if (hashList) {
  document.getElementById('list')?.setAttribute('hx-get', hashList);
  const sq = hashList.startsWith('/search') ? new URL(hashList, location.origin).searchParams.get('q') : null;
  if (sq) (document.getElementById('q') as HTMLInputElement | null)?.setAttribute('value', sq);
}
// Wide screen and the overview chosen as the start view (toggle in its header).
else if (overviewFirst()) document.getElementById('list')?.setAttribute('hx-get', '/overview');
const initialList = document.getElementById('list')?.getAttribute('hx-get') ?? '/containers/needs-answer';
// Last list URL (with query) so stale lists can be re-fetched; last container for leaving search.
const state = { listUrl: initialList, containerUrl: initialList.startsWith('/search') ? '/containers/needs-answer' : initialList };

// v21: theme-init.js already asked for this list and the sidebar (`window.__boot`): paint those answers
// instead of the two `hx-trigger="load"` requests. A failed or different boot request: normal request.
const boot = (window as unknown as { __boot?: Boot }).__boot;
if (boot && !sameList(boot, initialList)) {
  boot.taken = true;
  if (boot.filled) document.getElementById('list')?.replaceChildren(); // rows of another view, painted before main.ts ran
} else if (boot) {
  const listEl = document.getElementById('list');
  const side = document.getElementById('sidebar');
  // Not removed: without `hx-trigger` htmx would fetch the list on every click into it (default `click`).
  listEl?.setAttribute('hx-trigger', 'boot-painted');
  boot.taken = true;
  side?.setAttribute('hx-trigger', 'mail-changed from:body');
  state.listUrl = boot.url;
  if (!boot.url.startsWith('/search')) state.containerUrl = boot.url;
  const paint = (el: HTMLElement, html: string) =>
    htmx.swap(el, html, { swapStyle: 'innerHTML' } as never, { eventInfo: { target: el, elt: el } } as never);
  void bootText(boot.list).then((html) => {
    // Another list was asked for meanwhile (tab bar, sidebar, `g` chord, hash): it wins.
    if (!listEl || state.listUrl !== boot.url) return;
    if (html === null) { void htmx.ajax('get', boot.url, '#list'); return; }
    if (cacheable(boot.url)) lists.put(boot.url, html);
    // The rows theme-init.js pre-painted are emptied first: htmx matches new elements to old ones by `id`
    // (stack heads) and re-applies the server's `class` at settle, which dropped the cursor's `selected`
    // that `restore` had just set (C8, 1 load in 6 to 10: only when the pre-paint won the race).
    if (boot.filled) listEl.replaceChildren();
    paint(listEl, html);
    // The rows came from the device (sw.js `boot`): the answer from the server morphs in.
    if (boot.copy?.list) refresh(boot.url, '#list');
  });
  void bootText(boot.sidebar).then((html) => {
    if (!side || side.childElementCount) return; // a `mail-changed` refresh came first
    if (html === null) void htmx.ajax('get', '/sidebar', { target: '#sidebar', swap: 'innerHTML' });
    else paint(side, html);
    if (html !== null && boot.copy?.sidebar) refresh('/sidebar', '#sidebar');
  });
}

const app = document.getElementById('app');
// Kept views (`view-park.ts`) swap which element is `#list`: always look it up.
const listEl = (): HTMLElement | null => document.getElementById('list');
const q = document.getElementById('q') as HTMLInputElement | null;
const backToContainer = () => void htmx.ajax('get', state.containerUrl, '#list');
let fresh = true; // next list swap shows another view (not a refresh of the same one)
let top = 0;
let painted = ''; // list URL painted from the list cache; its response is morphed in
let paintedHtml = ''; // that copy: an equal answer is not swapped at all (v22)

document.body.addEventListener('htmx:beforeRequest', (e) => {
  const d = (e as CustomEvent).detail as {
    elt: Element;
    pathInfo?: { requestPath: string; finalRequestPath?: string };
    target?: Element;
  };
  // An emptied search box goes back to the container instead of an empty search.
  if (d.elt === q && q && !q.value.trim()) {
    e.preventDefault();
    backToContainer();
    return;
  }
  if (d.target?.id === 'list' && d.pathInfo) {
    const url = d.pathInfo.finalRequestPath ?? d.pathInfo.requestPath;
    const change = !sameView(url, state.listUrl);
    if (change) fresh = true;
    state.listUrl = url;
    if (!url.startsWith('/search')) state.containerUrl = url;
    // v20: another view seen before paints its last copy now; the answer morphs into it.
    const copy = change && cacheable(url) ? lists.get(url) : undefined;
    const from = shown.url;
    views.now = url;
    painted = '';
    // Kept views: the element of a view seen before comes back as it was (no parse, no new style).
    const keptHtml = copy ? views.take(from, url) : null;
    if (keptHtml !== null) {
      const el = listEl()!;
      painted = url;
      paintedHtml = keptHtml; // an equal answer leaves the kept rows as they are ('' = always morph)
      for (const name of ['htmx:afterSwap', 'htmx:afterSettle']) el.dispatchEvent(new CustomEvent(name, { bubbles: true, detail: { target: el, elt: el } }));
    } else if (copy && listEl()) {
      // Emptied first: htmx's per-node cleanup of the old rows costs more than the paint. fix2: at
      // scroll 0 while layout is clean (`dropRows`), so `restore` does not force a layout of the copy.
      // A view that can be kept leaves its element in the page instead (`views.leave`).
      const el = views.leave(from) ?? listEl()!;
      dropRows(el);
      htmx.swap(el, copy, { swapStyle: 'innerHTML' } as never, { eventInfo: { target: el, elt: el } } as never);
      painted = url;
      paintedHtml = copy;
    }
  }
});

// v20: keep the answers for the caches; a list painted from its copy gets the answer morphed in.
document.body.addEventListener('htmx:beforeSwap', (e) => {
  const d = (e as CustomEvent).detail as {
    target?: Element; xhr?: XMLHttpRequest; serverResponse?: string; swapOverride?: string;
    pathInfo?: { requestPath: string; finalRequestPath?: string };
  };
  const url = d.pathInfo?.finalRequestPath ?? d.pathInfo?.requestPath ?? '';
  if (d.xhr?.status !== 200 || typeof d.serverResponse !== 'string') return;
  if (d.target?.id === 'list' && cacheable(url)) {
    lists.put(url, d.serverResponse);
    if (painted === url) {
      // v22: the copy on screen is the answer: no morph (it walks every row for nothing).
      if (d.serverResponse === paintedHtml) (d as { shouldSwap?: boolean }).shouldSwap = false;
      else d.swapOverride = 'morph';
      painted = '';
      paintedHtml = '';
    }
  }
  // fix WP-6: a view change replaces every row. htmx's per-node cleanup of the old rows (removeChild
  // + cleanup events per node) was ~40% of `g z` at 4x; islands still get their dispose event.
  if (d.target?.id === 'list' && fresh && d.swapOverride !== 'morph' && (d as { shouldSwap?: boolean }).shouldSwap !== false) {
    // A view that can be kept stays in the page; the answer goes into a new, empty `#list`.
    const next = views.leave(shown.url);
    if (next) (d as { target?: Element }).target = next;
    dropRows(next ?? d.target);
  }
  const id = threadIdOf(url);
  if (d.target?.id === 'pane' && id && /^\/threads\/\d+$/.test(url)) {
    threads.put(id, d.serverResponse);
    // A late answer for a thread the reader has left (closed, or another one opened from the cache).
    const w = wantedThread();
    if (w !== undefined && w !== id) (d as { shouldSwap?: boolean }).shouldSwap = false;
  }
  // A reply / forward changes its thread: drop the copies.
  if (url.startsWith('/send')) threads.clear();
});

function dropRows(el: Element): void {
  el.querySelectorAll('[data-island]').forEach((i) => i.dispatchEvent(new CustomEvent('htmx:beforeCleanupElement')));
  // fix2: emptied first, then scrolled: the forced layout is of an empty list (zen's class toggle made
  // the old rows dirty, so scrolling them first laid them all out); `restore` then skips the scroll.
  el.replaceChildren();
  el.scrollTop = 0;
  atTop();
}

// Any thread load into the pane (also plain `hx-get` links, e.g. on Sync problems) is the one wanted.
document.body.addEventListener('htmx:beforeRequest', (e) => {
  const d = (e as CustomEvent).detail as { target?: Element; pathInfo?: { requestPath?: string } };
  const m = /^\/threads\/(\d+)$/.exec(d.pathInfo?.requestPath ?? '');
  if (d.target?.id === 'pane' && m) wantThread(m[1]!);
});

// v20: a list or thread that failed to load shows an error block with a focused Retry (Enter);
// a background refresh of a list on screen fails quietly (the offline banner tells).
function loadFailed(e: Event): void {
  const d = (e as CustomEvent).detail as {
    target?: Element; xhr?: XMLHttpRequest; requestConfig?: { verb?: string };
    pathInfo?: { requestPath: string; finalRequestPath?: string };
  };
  const t = d.target;
  if (!t || !/^(list|pane)$/.test(t.id) || d.xhr?.status === 401) return;
  if ((d.requestConfig?.verb ?? 'get') !== 'get') return;
  const url = d.pathInfo?.finalRequestPath ?? d.pathInfo?.requestPath ?? '';
  if (!url) return;
  // A refresh of the view on screen (also with the `limit` / `tzo` it adds) keeps its rows: the
  // offline banner tells. Prod: a Fly restart answered 502 and the Projects rows were replaced.
  if (t.id === 'list' && keepRows({ url, shown: shown.url, painted })) { painted = ''; return; }
  const status = d.xhr?.status ? `The server answered ${d.xhr.status}.` : 'No answer from the server.';
  const box = document.createElement('div');
  box.className = 'load-error';
  box.setAttribute('role', 'alert');
  box.innerHTML = '<p class="load-error-title"></p><p class="load-error-why"></p><button type="button" class="btn btn-primary" data-retry-load>Retry <kbd>↵</kbd></button>';
  box.querySelector('.load-error-title')!.textContent = t.id === 'list' ? 'This list could not be loaded.' : 'This conversation could not be loaded.';
  box.querySelector('.load-error-why')!.textContent = status;
  const btn = box.querySelector<HTMLButtonElement>('[data-retry-load]')!;
  btn.addEventListener('click', () => {
    btn.disabled = true;
    void htmx.ajax('get', url, `#${t.id}`);
  });
  t.replaceChildren(box);
  if (t.id === 'pane') { app?.classList.add('has-pane'); listEl()?.setAttribute('inert', ''); }
  btn.focus();
}
document.body.addEventListener('htmx:responseError', loadFailed);
document.body.addEventListener('htmx:sendError', loadFailed);

// Back / Forward between an open thread and its list (nav-history.ts). A step to another view
// also fires `hashchange` (below), which loads that view.
addEventListener('popstate', (e) => {
  if (ownStep()) return;
  const url = fromHash(zenFromHash(location.hash));
  if (url && url !== state.listUrl) return;
  const id = (e.state as PaneState | null)?.pane;
  if (id) openThread(id, false);
  else closeReader();
});

// A list URL typed or pasted into the address bar (hash only: no reload) opens that view.
addEventListener('hashchange', () => {
  const url = fromHash(zenFromHash(location.hash));
  if (url && url !== state.listUrl) {
    closeReader();
    if (q && !url.startsWith('/search')) q.value = '';
    void htmx.ajax('get', url, '#list');
  }
});

// Moves, live events: re-fetch the current list; cursor, picks and open stacks are restored.
// Morphed in place: unchanged rows are not touched, so nothing blinks.
document.body.addEventListener('list-stale', () => refresh(state.listUrl, '#list'));

q?.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && q.value) {
    q.value = '';
    backToContainer();
  }
});

// cascivo's htmx glue moves focus into swapped content when nothing had focus. That steals the
// single-key shortcuts into a control, so give focus back to the page.
let focusWasIdle = false;
document.addEventListener('htmx:beforeSwap', (e) => {
  focusWasIdle = !document.activeElement || document.activeElement === document.body;
  if (((e as CustomEvent).detail?.target as Element | undefined)?.id === 'list') top = listEl()?.scrollTop ?? 0;
});
document.addEventListener('htmx:afterSettle', (e) => {
  const t = (e as CustomEvent).detail?.target as Element | undefined;
  const a = document.activeElement as HTMLElement | null;
  if (focusWasIdle && t && /^(list|sidebar|preview|toast-root)$/.test(t.id) && a && t.contains(a)) a.blur();
  if (focusWasIdle && t?.id === 'pane' && t.querySelector('article[data-thrid]')) {
    // Space / arrows scroll the one scroller of the reader (its body), not an idle page.
    if (a && t.contains(a)) a.blur();
    t.querySelector<HTMLElement>('.thread-body')?.focus({ preventScroll: true });
  }
});

document.body.addEventListener('htmx:afterSwap', (e) => {
  const target = (e as CustomEvent).detail?.target as Element | undefined;
  // The rail shows while the agenda has content: a class, not `#app:has(#agenda:not(:empty))`,
  // which made every DOM change in the app recheck the root (native-feel P1).
  if (target?.id === 'agenda') document.getElementById('app')?.classList.toggle('rail-on', target.childNodes.length > 0);
  // Mark the sidebar link of the current list (container, view, label or spam).
  // Filters (`f`) do not change which view is current.
  const current = withoutF(state.listUrl);
  document.querySelectorAll<HTMLElement>('#sidebar [hx-target="#list"]').forEach((a) => {
    if (a.getAttribute('hx-get') === current) a.setAttribute('aria-current', 'true');
    else a.removeAttribute('aria-current');
  });
  if (target?.id === 'list') {
    shown.url = state.listUrl;
    remember(state.listUrl);
    // A morph is a refresh of the same view; it must not use up the `fresh` of a view change in flight.
    const refreshed = wasMorph(target);
    const isNew = fresh && !refreshed;
    const hash = zenHash(toHash(state.listUrl));
    if (hash) viewHash(hash, isNew);
    restore(isNew);
    if (!isNew && target) (target as HTMLElement).scrollTop = top;
    if (!refreshed) fresh = false;
    drawAfterPaint(); // Overview rows below the fold (`later.ts`)
  }
  // A thread, compose or rules page opens in place, over the list.
  if (target?.id === 'pane') {
    delete (target as HTMLElement).dataset.closing;
    app?.classList.add('has-pane');
    listEl()?.setAttribute('inert', '');
    target.scrollTop = 0;
    const id = target.querySelector<HTMLElement>(':scope > article[data-thrid]')?.dataset.thrid;
    if (id) paneShown(id);
  }
  if (target?.id === 'pane' || target?.id === 'list') syncTitle();
  localizeTimes(target ?? document);
  autoLoadImages(target ?? document);
  sizeFrames(target ?? document);
});

// A click outside a picker cancels a pending auto-advance (`]`, `e` … in the reader).
// native-feel P1: a right click on a row opens the row menu at the pointer (Shift keeps the browser's).
document.addEventListener('contextmenu', (e) => {
  const el = e.target as Element;
  const row = el.closest<HTMLElement>('#list .thread-row');
  if (!row || e.shiftKey || el.closest('input, textarea, .screener select')) return;
  e.preventDefault();
  setCursor(row, false);
  void import('./row-menu').then((m) => m.openMenu({ x: e.clientX, y: e.clientY }, row, true));
});
document.addEventListener('pointerdown', (e) => {
  if (!(e.target as Element).closest?.('.palette, dialog')) disarmAdvance();
}, { capture: true });
// native-feel P1: a row is selected on mouse down, as in a desktop list (the open follows on click;
// the cursor's prefetch starts ~100 ms sooner). Buttons, picks and modified clicks keep their own.
document.addEventListener('pointerdown', (e) => {
  const el = e.target as Element;
  const row = el.closest?.<HTMLElement>('#list .thread-row');
  if (!row || e.pointerType !== 'mouse' || e.button || e.shiftKey || e.metaKey || e.ctrlKey || el.closest('[data-act], .lead, a[href]:not(.line), input, select, button')) return;
  setCursor(row, false);
});

const palette = (mode?: string) => window.dispatchEvent(new CustomEvent('open-palette', { detail: { mode } }));

document.addEventListener('click', (e) => {
  const el = e.target as Element;
  const act = el.closest<HTMLElement>('[data-act]');
  // The row ⋯ menu is one popover outside the list: it carries the row it was opened for.
  const row = el.closest<HTMLElement>('#list .thread-row') ?? (el.closest('#row-menu') as { row?: HTMLElement } | null)?.row ?? null;
  if (act) {
    e.preventDefault();
    if (row) setCursor(row, false);
    switch (act.dataset.act) {
      case 'toggle': toggleStack(stackOf(row)); break;
      case 'done': archive(row); break;
      case 'waiting': waiting(row); break;
      case 'todo': moveTo('todo', row); break;
      case 'trash': trash(row); break;
      case 'more': palette(); break;
      case 'menu': if (row) void import('./row-menu').then((m) => m.openMenu(act, row)); break;
      case 'move': palette('move'); break;
      case 'label': palette('label'); break;
      case 'project': openProjectPicker(); break;
      case 'kaihuman': kaihuman(); break;
      case 'read': markStackRead(row); break;
      case 'clear': clearPicks(); break;
      case 'pick-all': pickAll(true); break;
      case 'all-done': void bulkAll('done'); break;
      case 'delete-in': deleteIn(undefined, row); break;
      case 'all-trash': void bulkAll('trash'); break;
      case 'mark-read': markRead(true, row); break;
      case 'mark-unread': markRead(false, row); break;
      case 'spam': reportSpam(row); break;
      case 'export': exportSelected(row); break;
      case 'load-images': loadVisibleImages(); break;
      case 'export-github': exportSelectedToGithub(row); break;
    }
    return;
  }
  if (row) {
    // Ctrl/Cmd-click on the subject keeps the browser's "open in new tab".
    if ((e.metaKey || e.ctrlKey) && el.closest('a.line')) return;
    e.preventDefault();
    const screener = !!row.closest('.screener');
    if (!screener && (e.shiftKey || el.closest('.lead'))) {
      setCursor(row, false);
      togglePick(row, e.shiftKey);
    } else {
      setCursor(row, false);
      if (isHead(row)) toggleStack(stackOf(row));
      else if (row.dataset.thrid) openRow(row);
    }
    return;
  }
  if (el.closest('[data-back]')) closeReader();
  if (el.closest('[data-palette]')) palette();
  const nav = el.closest<HTMLElement>('#sidebar a[hx-get]');
  if (nav) {
    e.preventDefault();
    nav.blur();
    if (nav.getAttribute('hx-target') === '#list') closeReader();
  }
});

initShellGuard();
initFilters();
initOverview();
initToday();
initZen();
initFold();
initMore();
initCalendar();
initScreener();
initProgress();
initSent();
initTheme();
initBarMenu();
initView();
initLiveUpdates();
initPrefetch();
initImages();
// v21: on-device AI is its own chunk, loaded when idle after the first paint and only where the API exists.
if (['Summarizer', 'LanguageModel', 'Rewriter'].some((k) => k in globalThis)) {
  const later = (f: () => void) => ('requestIdleCallback' in window ? requestIdleCallback(f, { timeout: 3000 }) : setTimeout(f, 1500));
  // A tab open across a deploy asks for a chunk that is gone: no AI buttons, nothing else breaks.
  later(() => void import('./local-ai').then((m) => m.initLocalAI(), () => undefined));
}
initRsvpRows();
initHelp();
mountIslands();
localizeTimes(document);
autoLoadImages(document);
sizeFrames(document);
addEventListener('resize', () => sizeFrames(document));
// Relative times ("10min ago") age while the page stays open.
setInterval(() => localizeTimes(document), 60_000);
