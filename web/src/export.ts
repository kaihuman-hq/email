// Exports: threads → Markdown (zip / combined), contacts → CSV. Downloads go through a hidden
// form so the browser streams the attachment (no fetch/blob buffering).
import { toast } from './toast';

export type ExportFormat = 'zip' | 'combined';
export type ContactKind = 'senders' | 'recipients' | 'all';

/** Most threads per export (server cap). */
export const MAX_EXPORT = 500;

function submit(method: 'get' | 'post', action: string, fields: Record<string, string>): void {
  const f = document.createElement('form');
  f.method = method;
  f.action = action;
  f.hidden = true;
  for (const [name, value] of Object.entries(fields)) {
    const i = document.createElement('input');
    i.type = 'hidden';
    i.name = name;
    i.value = value;
    f.append(i);
  }
  document.body.append(f);
  f.submit();
  f.remove();
}

export function exportThreads(ids: (string | number)[], format: ExportFormat = 'zip'): void {
  const list = [...new Set(ids.map(String).filter((s) => /^\d+$/.test(s)))];
  if (!list.length) return;
  if (list.length > MAX_EXPORT) return void toast(`Too many conversations (max ${MAX_EXPORT})`);
  submit('post', '/export/threads', { ids: list.join(','), format });
}

export function exportContacts(kind: ContactKind): void {
  submit('get', '/export/contacts.csv', { kind });
}

// The list view last loaded into #list, as the server's `view=` value.
let listUrl = document.getElementById('list')?.getAttribute('hx-get') ?? '';

export function viewKey(url: string = listUrl): string | null {
  const u = new URL(url, location.origin);
  const p = u.pathname;
  if (p.startsWith('/containers/')) return `container:${decodeURIComponent(p.slice(12))}`;
  if (p === '/view/needs-action' || p === '/needs-action') return 'needs-action';
  if (p === '/view/label' || p === '/labels/threads') return `label:${u.searchParams.get('label') ?? ''}`;
  if (p === '/groups/threads') return `group:${u.searchParams.get('key') ?? ''}`;
  return null;
}

export function exportView(format: ExportFormat): void {
  const view = viewKey();
  if (!view) return void toast('This view cannot be exported');
  submit('get', '/export/threads', { view, format });
}

export function initExport(): void {
  document.body.addEventListener('htmx:beforeRequest', (e) => {
    const c = (e as CustomEvent).detail as { elt?: Element; target?: Element; requestConfig?: { verb?: string; path?: string } };
    if (c.target?.id === 'list' && c.requestConfig?.verb === 'get' && c.requestConfig.path) listUrl = c.requestConfig.path;
  });
  const onBulk = (e: Event) => {
    const d = (e as CustomEvent<{ ids?: (string | number)[]; format?: ExportFormat }>).detail;
    if (d?.ids?.length) exportThreads(d.ids, d.format === 'combined' ? 'combined' : 'zip');
  };
  window.addEventListener('bulk-export', onBulk);
  // Dispatched on `document` too; skip events that already bubbled up to window.
  document.addEventListener('bulk-export', (e) => { if (!e.bubbles) onBulk(e); });
}
