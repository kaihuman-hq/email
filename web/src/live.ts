import htmx from 'htmx.org';

export function initLiveUpdates(state: { listUrl: string }): void {
  const es = new EventSource('/events');
  const refresh = () => {
    htmx.trigger(document.body, 'mail-changed');
    htmx.ajax('get', state.listUrl, '#list');
  };
  for (const t of ['new_mail', 'thread_updated', 'outbox_status']) es.addEventListener(t, refresh);
}
