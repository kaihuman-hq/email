// Calendar write routes (r2 D7, `docs/workflow-api.md`, "Calendar"). JSON in, JSON out; errors become `ApiError`.
import type { EventInput, Scope } from './edit-core.ts';
import type { CalEvent } from './types.ts';

export class ApiError extends Error {
  readonly code: string;
  readonly status: number;
  constructor(code: string, status: number, message = '') {
    super(message || code);
    this.code = code;
    this.status = status;
  }
}

async function call<T>(url: string, body?: unknown): Promise<T> {
  let res: Response;
  try {
    res = await fetch(url, {
      method: body === undefined ? 'GET' : 'POST',
      credentials: 'same-origin',
      headers: { Accept: 'application/json', 'Content-Type': 'application/json', 'HX-Request': 'true' },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
  } catch {
    throw new ApiError('network', 0);
  }
  const data = (await res.json().catch(() => ({}))) as { error?: string; message?: string; reason?: string };
  if (!res.ok) throw new ApiError(data.error || `http_${res.status}`, res.status, data.message || data.reason || '');
  return data as T;
}

const path = (id: string): string => `/calendar/events/${encodeURIComponent(id)}`;

export const getEvent = (id: string): Promise<CalEvent> => call(path(id));
export const createEvent = (input: EventInput, notify: boolean): Promise<CalEvent> =>
  call('/calendar/events', { ...input, notify });
export const updateEvent = (id: string, patch: EventInput, etag: string, scope: Scope, notify: boolean): Promise<CalEvent> =>
  call(path(id), { ...patch, etag, scope, notify });
export const deleteEvent = (id: string, etag: string, scope: Scope, notify: boolean): Promise<{ ok: boolean }> =>
  call(`${path(id)}/delete`, { etag, scope, notify });
export const rsvp = (id: string, answer: 'accepted' | 'declined' | 'tentative', scope: 'this' | 'all'): Promise<CalEvent> =>
  call(`${path(id)}/rsvp`, { answer, scope });

/** Toast text for a failed write. */
export function failText(e: unknown): string {
  const code = e instanceof ApiError ? e.code : 'network';
  if (code === 'changed') return 'Changed elsewhere, reloaded';
  if (code === 'read_only') return 'Calendar is read only';
  if (code === 'not_connected') return 'Calendar is not connected';
  if (code === 'invalid') return "Couldn't save: invalid event";
  if (code === 'network') return "Couldn't reach the server";
  return "Couldn't save to Google Calendar";
}
