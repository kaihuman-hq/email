// Pure helpers for the live connection (`/events` SSE): reconnect backoff and status text.
export type LiveState = 'connecting' | 'connected' | 'reconnecting';

/** Delay before reconnect attempt `n` (0-based): 1 s, 2 s, 4 s … capped at 30 s. */
export const backoff = (n: number): number => Math.min(30_000, 1000 * 2 ** Math.max(0, Math.min(n, 15)));

/** `3 s ago`, `5 min ago`, `2 h ago`, `never`. */
export function ago(at: number | undefined, now: number): string {
  if (!at) return 'never';
  const s = Math.max(0, Math.round((now - at) / 1000));
  if (s < 60) return `${s} s ago`;
  if (s < 3600) return `${Math.round(s / 60)} min ago`;
  return `${Math.round(s / 3600)} h ago`;
}

/**
 * EventSource gives up for good (readyState CLOSED) when a (re)connect gets an HTTP error,
 * e.g. a 502 from the Pages proxy while the backend restarts: then we must reconnect ourselves.
 */
export const needsManualReconnect = (readyState: number): boolean => readyState === 2;
