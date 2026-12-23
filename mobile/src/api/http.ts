// HTTP back end: /api/v1 on the paired server, Bearer token (mock demo: none needed).
import type {
  Api, ActionsOut, Draft, Home, Identity, ListPage, LiveEvent, Meta, Op, PairOut, Prefs,
  SearchOut, SendIn, SendOut, Sender, Suggestion, ThreadDoc, Upload, View2, DevicePut,
} from './types';
import { triage } from './http-triage';
import { manage } from './http-manage';
import { zeroHttp } from './http-zero';

export class ApiFailure extends Error {
  constructor(public status: number, public code: string, message: string) { super(message); }
}

export interface HttpConfig { base: string; token?: string; onUnauthorized?: () => void }

/** What http-triage.ts / http-manage.ts get: the JSON call, a query builder, the `/api/v1` root. */
export interface HttpCtx {
  call<T>(method: string, path: string, body?: unknown, raw?: boolean, contentType?: string): Promise<T>;
  qs(o: Record<string, string | number | undefined>): string;
  root: string;
  token?: string;
}

export function httpApi(cfg: HttpConfig): Api {
  const root = cfg.base.replace(/\/+$/, '') + '/api/v1';
  const headers = (extra?: Record<string, string>) => ({
    Accept: 'application/json',
    ...(cfg.token ? { Authorization: `Bearer ${cfg.token}` } : {}),
    ...extra,
  });

  async function call<T>(method: string, path: string, body?: unknown, raw = false, contentType?: string): Promise<T> {
    const ct = contentType ?? (body !== undefined && !raw ? 'application/json' : undefined);
    const init: RequestInit = { method, headers: headers(ct ? { 'Content-Type': ct } : undefined) };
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

  const ctx: HttpCtx = { call, qs, root, token: cfg.token };
  return {
    ...triage(ctx),
    ...manage(ctx),
    ...zeroHttp(ctx),
    meta: () => call<Meta>('GET', '/meta'),
    pair: (code, device) => call<PairOut>('POST', '/pair', { code, device }),
    home: (tzo) => call<Home>('GET', '/home' + qs({ tzo })),
    list: (view: View2, q = {}) => call<ListPage>('GET', `/list/${view}` + qs(q)),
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
      call<Upload>('POST', '/uploads' + qs({ name, type }), bytes as BodyInit, true, type),
    suggest: (q) => call<Suggestion[]>('GET', '/contacts/suggest' + qs({ q })),
    prefs: () => call<Prefs>('GET', '/prefs.json'),
    zeroTick: (day) => call<unknown>('POST', '/zero/tick', `day=${day}`, true, 'application/x-www-form-urlencoded'),
    device: {
      put: (d: DevicePut) => call<void>('PUT', '/device', d),
      del: () => call<void>('DELETE', '/device'),
    },
    events: (onEvent: (e: LiveEvent) => void) => openEvents(root + '/events', cfg.token, onEvent),
  };
}

const EVENTS = ['message', 'new_mail', 'mail-changed', 'resync', 'list-stale', 'draft-changed', 'cal-changed'];

/** SSE: EventSource on web with the mock (no header needed), react-native-sse elsewhere (Bearer header, also on web via XHR). */
function openEvents(url: string, token: string | undefined, onEvent: (e: LiveEvent) => void): () => void {
  const ES: typeof EventSource | undefined = (globalThis as { EventSource?: typeof EventSource }).EventSource;
  if (ES && (!token || token === 'mock')) {
    const es = new ES(url);
    const handler = (e: MessageEvent) => onEvent({ type: e.type, data: e.data });
    for (const t of EVENTS) es.addEventListener(t, handler as EventListener);
    return () => es.close();
  }
  let stop = () => {};
  let closed = false;
  import('react-native-sse').then(({ default: RNES }) => {
    if (closed) return;
    const es = new RNES<string>(url, { headers: token ? { Authorization: `Bearer ${token}` } : {} });
    for (const t of EVENTS) {
      (es as unknown as { addEventListener(t: string, f: (e: { data?: string | null }) => void): void })
        .addEventListener(t, (e) => onEvent({ type: t, data: e.data ?? undefined }));
    }
    stop = () => es.close();
  }).catch(() => {});
  return () => { closed = true; stop(); };
}
