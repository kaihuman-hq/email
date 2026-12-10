// Chunk (loaded after the first rows): watches `X-App-Build` on htmx answers, see build-core.ts.
import { autoReload, stale } from './build-core';
import { toast } from './toast';

let shown = false;

export function initBuildCheck(): void {
  const mine = document.querySelector<HTMLMetaElement>('meta[name=app-build]')?.content;
  const composing = () => !!document.querySelector('form#compose');
  const maybe = () => { if (shown && autoReload(document.hidden, composing())) location.reload(); };
  document.body.addEventListener('htmx:afterRequest', (e) => {
    const xhr = (e as CustomEvent<{ xhr?: XMLHttpRequest }>).detail?.xhr;
    if (shown || !stale(mine, xhr?.getResponseHeader('x-app-build'))) return;
    shown = true;
    toast('A new version of the app is ready', () => location.reload(), { label: 'Reload', key: '↻' });
    maybe();
  });
  document.addEventListener('visibilitychange', maybe);
}
