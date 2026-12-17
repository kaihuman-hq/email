// Push: notification payload -> route, badge value, device payload. Pure.
// Server payload (docs/plans/mobile-plan.md WP-S2): {aps:{alert,badge,"thread-id"}, thrid}.

/** Route for a tapped notification (expo-notifications `request.content.data`), or null. */
export function routeFromData(data: unknown): string | null {
  if (!data || typeof data !== 'object') return null;
  const d = data as Record<string, unknown>;
  // Daily Sweep nudge (zero plan F7): {sweep: true} or {route: "sweep"}
  if (d.sweep === true || d.route === 'sweep') return '/sweep';
  const id = d.thrid ?? d.thread;
  if (typeof id === 'string' || typeof id === 'number') return threadRoute(String(id));
  return null;
}

/** `kmail://thread/<id>` (or `/thread/<id>`) -> `/thread/<id>`. */
export function routeFromUrl(url: string): string | null {
  if (/^(?:kmail:\/\/|\/)sweep\/?(?:[?#]|$)/.test(url)) return '/sweep';
  const m = /^(?:kmail:\/\/|\/)thread\/([^/?#]+)/.exec(url);
  if (!m) return null;
  try { return threadRoute(decodeURIComponent(m[1])); } catch { return null; }
}

function threadRoute(id: string): string | null {
  return /^[A-Za-z0-9_.-]{1,64}$/.test(id) ? `/thread/${encodeURIComponent(id)}` : null;
}

/** App icon badge from the `open` count of an actions / home answer. */
export function badgeValue(open: unknown): number {
  const n = typeof open === 'number' ? open : Number(open);
  return Number.isFinite(n) && n > 0 ? Math.min(Math.floor(n), 99999) : 0;
}

/**
 * App icon badge from a Home (or actions) answer: threads in the Screener and Needs answer, the
 * same number the server puts on pushes (`zero::badge_count`). Older answers without `counts`
 * fall back to `open`; no answer yet = undefined (leave the badge alone).
 */
export function badgeFrom(h: { open?: unknown; counts?: { [view: string]: { total: number } } } | undefined): number | undefined {
  if (!h) return undefined;
  if (!h.counts) return h.open === undefined ? undefined : badgeValue(h.open);
  return badgeValue((h.counts.screener?.total ?? 0) + (h.counts['needs-answer']?.total ?? 0));
}

/** `apns_env` for the build: dev builds / simulator use the sandbox gateway. */
export function apnsEnv(isDev: boolean): 'sandbox' | 'production' {
  return isDev ? 'sandbox' : 'production';
}
