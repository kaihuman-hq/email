// HTTP back end: /api/v1 on the paired server, Bearer token (mock demo: none needed).
import type {
  Api, ActionsOut, Draft, Home, Identity, ListPage, LiveEvent, Meta, Op, PairOut, Prefs,
  SearchOut, SendIn, SendOut, Sender, Suggestion, ThreadDoc, Upload, View, DevicePut,
} from './types';

export class ApiFailure extends Error {
  constructor(public status: number, public code: string, message: string) { super(message); }
}

export interface HttpConfig { base: string; token?: string; onUnauthorized?: () => void }

export function httpApi(cfg: HttpConfig): Api {
  const root = cfg.base.replace(/\/+$/, '') + '/api/v1';
  const headers = (extra?: Record<string, string>) => ({
    Accept: 'application/json',
    ...(cfg.token ? { Authorization: `Bearer ${cfg.token}` } : {}),
    ...extra,
  });

  async function call<T>(method: string, path: string, body?: unknown, raw = false): Promise<T> {
    const init: RequestInit = { method, headers: headers(body !== undefined && !raw ? { 'Content-Type': 'application/json' } : undefined) };
    if (body !== undefined) init.body = raw ? (body as BodyInit) : JSON.stringify(body);
    let res: Response;
    try { res = await fetch(root + path, init); } catch (e) {
      throw new ApiFailure(0, 'network', 'No mail server answers at this address');
    }
    if (res.status === 401) cfg.onUnauthorized?.();
    if (!res.ok) {
      let code = 'http_' + res.status, message = res.statusText;
      try { const j = await res.json(); code = j.error?.code ?? code; message = j.error?.message ?? message; } catch { /* not json */ }
      throw new ApiFailure(res.status, code, message);
    }
    if (res.status === 204) return undefined as T;
    const type = res.headers.get('content-type') ?? '';
    return (type.includes('json') ? res.json() : res.text()) as Promise<T>;
  }
  const qs = (o: Record<string, string | number | undefined>) => {
    const p = Object.entries(o).filter(([, v]) => v !== undefined && v !== '')
      .map(([k, v]) => `${k}=${encodeURIComponent(String(v))}`);
    return p.length ? '?' + p.join('&') : '';
  };

  return {
    meta: () => call<Meta>('GET', '/meta'),
    pair: (code, device) => call<PairOut>('POST', '/pair', { code, device }),
    home: (tzo) => call<Home>('GET', '/home' + qs({ tzo })),
    list: (view: View, q = {}) => call<ListPage>('GET', `/list/${view}` + qs(q)),
    screener: () => call<{ senders: Sender[] }>('GET', '/screener'),
    thread: (id) => call<ThreadDoc>('GET', `/threads/${id}`),
    htmlUrl: (msg, images) => `${root}/messages/${msg}/html?images=${images ? 1 : 0}`,
    actions: (ops: Op[]) => call<ActionsOut>('POST', '/actions', { ops }),
    search: (q, snap, n) => call<SearchOut>('GET', '/search' + qs({ q, snap, n })),
    send: (input: SendIn) => call<SendOut>('POST', '/send', input),
    cancelSend: (id) => call<void>('DELETE', `/outbox/${id}`),
    identities: () => call<{ identities: Identity[] }>('GET', '/identities'),
    draft: {
      get: async (key) => (await call<Draft | string | undefined>('GET', `/drafts/${encodeURIComponent(key)}`)) as Draft ?? null,
      put: (key, body) => call<void>('PUT', `/drafts/${encodeURIComponent(key)}`, body),
      del: (key) => call<void>('DELETE', `/drafts/${encodeURIComponent(key)}`),
    },
    upload: (name, type, bytes) =>
      call<Upload>('POST', '/uploads' + qs({ name, type }), bytes as BodyInit, true),
    suggest: (q) => call<Suggestion[]>('GET', '/contacts/suggest' + qs({ q })),
    prefs: () => call<Prefs>('GET', '/prefs.json'),
    zeroTick: (day) => call<unknown>('POST', '/zero/tick', `day=${day}`, true),
    device: {
      put: (d: DevicePut) => call<void>('PUT', '/device', d),
      del: () => call<void>('DELETE', '/device'),
    },
    events: (onEvent: (e: LiveEvent) => void) => openEvents(root + '/events', cfg.token, onEvent),
  };
}

/** SSE: EventSource on web (cookie / mock), react-native-sse on native (Bearer header). */
function openEvents(url: string, token: string | undefined, onEvent: (e: LiveEvent) => void): () => void {
  const ES: typeof EventSource | undefined = (globalThis as { EventSource?: typeof EventSource }).EventSource;
  if (ES && !token) {
    const es = new ES(url);
    const handler = (e: MessageEvent) => onEvent({ type: e.type, data: e.data });
    for (const t of ['message', 'new_mail', 'mail-changed', 'resync', 'list-stale']) es.addEventListener(t, handler as EventListener);
    return () => es.close();
  }
  // Native: loaded lazily so the web bundle never needs it.
  let stop = () => {};
  import('react-native-sse').then(({ default: RNES }) => {
    const es = new RNES(url, { headers: token ? { Authorization: `Bearer ${token}` } : {} });
    es.addEventListener('message', (e) => onEvent({ type: 'message', data: (e as { data?: string }).data ?? undefined }));
    stop = () => es.close();
  }).catch(() => {});
  return () => stop();
}
