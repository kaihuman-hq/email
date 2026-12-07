// Pure helpers for the Pages Function proxy (web/functions/[[path]].ts).

/** Backend URL for a request URL, or null if it would leave the backend origin. */
export function buildTarget(requestUrl: string, backendUrl: string): string | null {
  let base: URL;
  try {
    base = new URL(backendUrl);
  } catch {
    return null;
  }
  const src = new URL(requestUrl);
  const target = new URL(base.origin);
  target.pathname = src.pathname;
  target.search = src.search;
  if (target.origin !== base.origin) return null;
  return target.toString();
}

/** Copy of the client headers without forwarding headers; adds X-Proxy-Auth when a secret is set. */
export function cleanHeaders(src: Headers, secret?: string): Headers {
  const h = new Headers(src);
  for (const k of [...h.keys()]) {
    const l = k.toLowerCase();
    if (l.startsWith('x-forwarded-') || l === 'forwarded' || l === 'x-proxy-auth') h.delete(k);
  }
  const s = secret?.trim();
  if (s) h.set('x-proxy-auth', s);
  return h;
}
