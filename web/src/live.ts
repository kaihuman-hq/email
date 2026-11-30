import htmx from 'htmx.org';

interface Ev { type?: string; gm_thrid?: number | string; id?: string; status?: string }

const parse = (e: Event): Ev => {
  try { return JSON.parse((e as MessageEvent).data) as Ev; } catch { return {}; }
};

export function initLiveUpdates(state: { listUrl: string }): void {
  const es = new EventSource('/events');
  const updated = new Set<string>();
  let timer: ReturnType<typeof setTimeout> | undefined;

  const flush = () => {
    timer = undefined;
    const ids = new Set(updated);
    updated.clear();
    htmx.trigger(document.body, 'mail-changed');
    const list = document.getElementById('list');
    const sel = document.querySelector<HTMLElement>('#list .thread-row.selected')?.dataset.thrid;
    const top = list?.scrollTop ?? 0;
    const picked = new Set(
      [...document.querySelectorAll<HTMLInputElement>('#list input.pick:checked')].map((i) => i.value),
    );
    void htmx.ajax('get', state.listUrl, '#list').then(() => {
      const l = document.getElementById('list');
      if (!l) return;
      if (sel) {
        for (const r of l.querySelectorAll<HTMLElement>('.thread-row')) {
          if (r.dataset.thrid === sel) r.classList.add('selected');
        }
      }
      for (const i of l.querySelectorAll<HTMLInputElement>('input.pick')) {
        if (picked.has(i.value)) i.checked = true;
      }
      l.scrollTop = top;
    });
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
  es.addEventListener('new_mail', schedule);
  es.addEventListener('thread_updated', schedule);
  es.addEventListener('outbox_status', (e) => {
    const d = parse(e);
    if (!d.id || !d.status) return;
    window.dispatchEvent(new CustomEvent('outbox-status', { detail: { id: d.id, status: d.status } }));
    if (d.status === 'sent' || d.status === 'sent_unarchived') htmx.trigger(document.body, 'mail-changed');
  });
}
