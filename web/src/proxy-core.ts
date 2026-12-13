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

/**
 * Copy of the client headers without forwarding headers; adds X-Proxy-Auth when a secret is set.
 * `x-client-ip` is never taken from the client: it is set from Cloudflare's `cf-connecting-ip`
 * (the backend reads it only behind the proxy-secret check, for agent audit and network class).
 */
export function cleanHeaders(src: Headers, secret?: string): Headers {
  const h = new Headers(src);
  for (const k of [...h.keys()]) {
    const l = k.toLowerCase();
    if (l.startsWith('x-forwarded-') || l === 'forwarded' || l === 'x-proxy-auth' || l === 'x-client-ip') h.delete(k);
  }
  const ip = src.get('cf-connecting-ip')?.trim();
  if (ip) h.set('x-client-ip', ip);
  const s = secret?.trim();
  if (s) h.set('x-proxy-auth', s);
  return h;
}
