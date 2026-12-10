// Eager part of the exports: tracks the list on screen and loads `export.ts` (a chunk) on a bulk
// export. The palette imports `export.ts` itself (it is a chunk too).

/** The list view last loaded into #list (`export.ts::viewKey` reads it). */
export const exportState = { listUrl: document.getElementById('list')?.getAttribute('hx-get') ?? '' };

export function initExport(): void {
  document.body.addEventListener('htmx:beforeRequest', (e) => {
    const c = (e as CustomEvent).detail as { target?: Element; requestConfig?: { verb?: string; path?: string } };
    if (c.target?.id === 'list' && c.requestConfig?.verb === 'get' && c.requestConfig.path) exportState.listUrl = c.requestConfig.path;
  });
  const onBulk = (e: Event) => {
    const d = (e as CustomEvent<{ ids?: (string | number)[]; format?: string }>).detail;
    if (d?.ids?.length) void import('./export').then((m) => m.exportThreads(d.ids!, d.format === 'combined' ? 'combined' : 'zip'));
  };
  window.addEventListener('bulk-export', onBulk);
  // Dispatched on `document` too; skip events that already bubbled up to window.
  document.addEventListener('bulk-export', (e) => { if (!e.bubbles) onBulk(e); });
}
