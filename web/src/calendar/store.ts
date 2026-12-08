// In-memory calendar store: fetches `GET /calendar/events` per UTC month (padded a day each side, as
// the server caches), keeps events by id, and takes optimistic changes (`apply` / `revert`) for the
// editing package. No DOM here: `emit` is called after every change (the view dispatches `cal-changed`).
import type { CalEvent, EventsResponse } from './types.ts';

export type OpKind = 'create' | 'update' | 'delete';
/** `create`: `event` is added; `update`: `patch` (or a whole `event`) is merged; `delete`: removed. */
export interface Op { kind: OpKind; id: string; event?: CalEvent; patch?: Partial<CalEvent> }

export interface Meta {
  loaded: boolean;
  connected: boolean;
  writable: boolean;
  tz: string;
  synced_at: number;
  stale: boolean;
  /** Short error code of the last failed fetch ("" = fine). */
  error: string;
}

interface Res { ok: boolean; status: number; json(): Promise<unknown> }
export type Fetcher = (url: string) => Promise<Res>;

export interface Store {
  readonly meta: Meta;
  get(from: number, to: number): Promise<CalEvent[]>;
  inRange(from: number, to: number): CalEvent[];
  byId(id: string): CalEvent | undefined;
  refresh(fresh?: boolean): Promise<void>;
  apply(op: Op): void;
  revert(op: Op): void;
}

const DAY = 86_400;

/** UTC month keys (`YYYY-MM`) touched by [from, to). */
export function monthKeys(from: number, to: number): string[] {
  const out: string[] = [];
  const d = new Date(from * 1000);
  let y = d.getUTCFullYear();
  let m = d.getUTCMonth();
  while (Date.UTC(y, m, 1) / 1000 < to) {
    out.push(`${y}-${String(m + 1).padStart(2, '0')}`);
    m++;
    if (m === 12) { m = 0; y++; }
  }
  return out;
}

export function monthRange(key: string): [number, number] {
  const [y, m] = key.split('-').map(Number) as [number, number];
  return [Date.UTC(y, m - 1, 1) / 1000 - DAY, Date.UTC(y, m, 1) / 1000 + DAY];
}

export function createStore(fetcher: Fetcher, emit: () => void = () => {}): Store {
  const events = new Map<string, CalEvent>();
  const months = new Map<string, Set<string>>();
  const inflight = new Map<string, Promise<void>>();
  const before = new WeakMap<Op, CalEvent | null>();
  const meta: Meta = { loaded: false, connected: false, writable: false, tz: '', synced_at: 0, stale: false, error: '' };

  const load = (key: string, fresh = false): Promise<void> => {
    const running = inflight.get(key);
    if (running && !fresh) return running;
    const [from, to] = monthRange(key);
    const p = (async () => {
      try {
        const res = await fetcher(`/calendar/events?from=${from}&to=${to}${fresh ? '&fresh=1' : ''}`);
        const body = (await res.json().catch(() => ({}))) as Partial<EventsResponse> & { error?: string };
        if (!res.ok) { meta.error = body.error || `http_${res.status}`; return; }
        const ids = new Set((body.events ?? []).map((e) => e.id));
        const old = months.get(key);
        if (old) {
          for (const id of old) {
            if (ids.has(id)) continue;
            if (![...months].some(([k, s]) => k !== key && s.has(id))) events.delete(id);
          }
        }
        for (const e of body.events ?? []) events.set(e.id, e);
        months.set(key, ids);
        Object.assign(meta, {
          loaded: true, error: '', connected: !!body.connected, writable: !!body.writable,
          tz: body.tz ?? '', synced_at: body.synced_at ?? 0, stale: !!body.stale,
        });
      } catch {
        meta.error = 'network';
      } finally {
        inflight.delete(key);
        emit();
      }
    })();
    inflight.set(key, p);
    return p;
  };

  const inRange = (from: number, to: number): CalEvent[] =>
    [...events.values()].filter((e) => e.start_ts < to && Math.max(e.end_ts, e.start_ts + 1) > from).sort((a, b) => a.start_ts - b.start_ts);

  return {
    meta,
    inRange,
    byId: (id) => events.get(id),
    async get(from, to) {
      await Promise.all(monthKeys(from, to).filter((k) => !months.has(k)).map((k) => load(k)));
      return inRange(from, to);
    },
    async refresh(fresh = false) {
      await Promise.all([...months.keys()].map((k) => load(k, fresh)));
    },
    apply(op) {
      const cur = events.get(op.id) ?? null;
      before.set(op, cur ? { ...cur } : null);
      if (op.kind === 'delete') events.delete(op.id);
      else if (op.kind === 'create' && op.event) events.set(op.id, op.event);
      else if (cur || op.event) events.set(op.id, { ...(cur ?? op.event!), ...(op.event ?? {}), ...(op.patch ?? {}) } as CalEvent);
      emit();
    },
    revert(op) {
      if (!before.has(op)) return;
      const prev = before.get(op)!;
      before.delete(op);
      if (prev) events.set(op.id, prev);
      else events.delete(op.id);
      emit();
    },
  };
}

/** The app's store: `cal-changed` is dispatched on `#calendar` after every change. */
export const store: Store = createStore(
  (url) => fetch(url, { headers: { Accept: 'application/json' }, credentials: 'same-origin' }),
  () => { if (typeof document !== 'undefined') document.getElementById('calendar')?.dispatchEvent(new CustomEvent('cal-changed', { bubbles: true })); },
);
