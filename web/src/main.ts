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

(window as unknown as { htmx: typeof htmx }).htmx = htmx;
installCascivoHtmx();

document.body.addEventListener('htmx:responseError', (e) => {
  const xhr = (e as CustomEvent).detail?.xhr as XMLHttpRequest | undefined;
  if (xhr?.status === 401) location.href = '/login';
});

// Remember the last list URL so live events can re-fetch it.
export const state = {
  listUrl: document.getElementById('list')?.getAttribute('hx-get') ?? '/containers/needs-answer',
};
document.body.addEventListener('htmx:beforeRequest', (e) => {
  const d = (e as CustomEvent).detail as { elt: Element; pathInfo?: { requestPath: string }; target?: Element };
  if (d.target?.id === 'list' && d.pathInfo) state.listUrl = d.pathInfo.requestPath;
});
// Mark active container.
document.body.addEventListener('htmx:afterSwap', () => {
  const m = state.listUrl.match(/^\/containers\/([\w-]+)/);
  document.querySelectorAll('.container-link').forEach((a) => {
    const on = !!m && (a as HTMLElement).dataset.container === m[1];
    if (on) a.setAttribute('aria-current', 'true');
    else a.removeAttribute('aria-current');
  });
});

initLiveUpdates(state);
initImages();
mountIslands();
