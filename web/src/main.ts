// Package notes: cascivo docs (using-htmx-solid.md) name `@cascivo/css` for markup; per the brief we
// use @cascivo/themes (light-dark.css) + @cascivo/elements (elements.css, htmx glue) only.
import '@cascivo/themes/light-dark.css';
import '@cascivo/elements/elements.css';
import './app.css';
import htmx from 'htmx.org';
import { install as installCascivoHtmx } from '@cascivo/elements/htmx';
import { mountIslands } from './islands/mount';
import { initLiveUpdates } from './live';
import { initImages } from './images';
import { initTheme } from './theme';
import { localizeTimes } from './time';
import { sizeFrames } from './images';

(window as unknown as { htmx: typeof htmx }).htmx = htmx;
installCascivoHtmx();

document.body.addEventListener('htmx:responseError', (e) => {
  const xhr = (e as CustomEvent).detail?.xhr as XMLHttpRequest | undefined;
  if (xhr?.status === 401) location.href = '/login';
});

const initialList = document.getElementById('list')?.getAttribute('hx-get') ?? '/containers/needs-answer';
// Last list URL (with query) so live events can re-fetch it; last container for leaving search.
export const state = { listUrl: initialList, containerUrl: initialList };

const app = document.getElementById('app');
const q = document.getElementById('q') as HTMLInputElement | null;
const backToContainer = () => void htmx.ajax('get', state.containerUrl, '#list');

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
    state.listUrl = d.pathInfo.finalRequestPath ?? d.pathInfo.requestPath;
    if (state.listUrl.startsWith('/containers/')) state.containerUrl = state.listUrl;
  }
});

q?.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && q.value) {
    q.value = '';
    backToContainer();
  }
});

// cascivo's htmx glue moves focus into swapped content when nothing had focus. For the
// sidebar and list that steals j/k into a control, so give focus back to the page there.
let focusWasIdle = false;
document.addEventListener('htmx:beforeSwap', () => {
  focusWasIdle = !document.activeElement || document.activeElement === document.body;
});
document.addEventListener('htmx:afterSettle', (e) => {
  const t = (e as CustomEvent).detail?.target as Element | undefined;
  const a = document.activeElement as HTMLElement | null;
  if (focusWasIdle && t && (t.id === 'list' || t.id === 'sidebar') && a && t.contains(a)) a.blur();
});

document.body.addEventListener('htmx:afterSwap', (e) => {
  const target = (e as CustomEvent).detail?.target as Element | undefined;
  // Mark active container.
  const m = state.listUrl.match(/^\/containers\/([\w-]+)/);
  document.querySelectorAll('.container-link').forEach((a) => {
    const on = !!m && (a as HTMLElement).dataset.container === m[1];
    if (on) a.setAttribute('aria-current', 'true');
    else a.removeAttribute('aria-current');
  });
  // Narrow screens show either the list or the pane.
  if (target?.id === 'pane') app?.classList.add('has-pane');
  localizeTimes(target ?? document);
  sizeFrames(target ?? document);
});

document.addEventListener('click', (e) => {
  const el = e.target as Element;
  const row = el.closest<HTMLElement>('#list .thread-row');
  if (row) {
    e.preventDefault();
    document.querySelectorAll('#list .thread-row.selected').forEach((r) => r.classList.remove('selected'));
    row.classList.add('selected');
    row.classList.remove('unread');
    row.querySelector('.dot')?.remove();
  }
  if (el.closest('[data-back]')) app?.classList.remove('has-pane');
  if (el.closest('[data-palette]')) window.dispatchEvent(new CustomEvent('open-palette'));
  if (el.closest('a.container-link')) app?.classList.remove('has-pane');
  if (el.closest('a.container-link, a.rules-link')) e.preventDefault();
});

initTheme();
initLiveUpdates(state);
initImages();
mountIslands();
localizeTimes(document);
sizeFrames(document);
addEventListener('resize', () => sizeFrames(document));
