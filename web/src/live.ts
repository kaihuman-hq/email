import htmx from 'htmx.org';

interface Ev { type?: string; gm_thrid?: number | string; id?: string; status?: string }

const parse = (e: Event): Ev => {
  try { return JSON.parse((e as MessageEvent).data) as Ev; } catch { return {}; }
};

/** Server events → debounced `list-stale` (main re-fetches the list and keeps its state). */
export function initLiveUpdates(): void {
  const es = new EventSource('/events');
  const updated = new Set<string>();
  let timer: ReturnType<typeof setTimeout> | undefined;

  const flush = () => {
    timer = undefined;
    const ids = new Set(updated);
    updated.clear();
    htmx.trigger(document.body, 'mail-changed');
    htmx.trigger(document.body, 'list-stale');
    const open = document.querySelector<HTMLElement>('#pane article[data-thrid]')?.dataset.thrid;
    if (open && ids.has(open) && !document.querySelector('#pane #compose')) {
      void htmx.ajax('get', `/threads/${encodeURIComponent(open)}`, '#pane');
    }
  };
  const schedule = (e: Event) => {
    const d = parse(e);
    if (d.gm_thrid !== undefined) updated.add(String(d.gm_thrid));
    clearTimeout(timer);
    timer = setTimeout(flush, 300);
  };
  es.addEventListener('new_mail', (e) => {
    const id = parse(e).gm_thrid;
    if (id !== undefined) window.dispatchEvent(new CustomEvent('mail-arrived', { detail: String(id) }));
    schedule(e);
  });
  es.addEventListener('thread_updated', schedule);
  es.addEventListener('outbox_status', (e) => {
    const d = parse(e);
    if (!d.id || !d.status) return;
    window.dispatchEvent(new CustomEvent('outbox-status', { detail: { id: d.id, status: d.status } }));
    if (d.status === 'sent' || d.status === 'sent_unarchived') htmx.trigger(document.body, 'mail-changed');
  });
}
