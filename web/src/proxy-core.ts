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
 * Copy of the client headers without forwarding or proxy headers. The secret itself is never
 * sent: `signHeader` adds `X-Proxy-Sig`, which carries the client IP (from Cloudflare's
 * `cf-connecting-ip`) under an HMAC, so the backend never reads a client IP from a plain header.
 */
export function cleanHeaders(src: Headers): Headers {
  const h = new Headers(src);
  for (const k of [...h.keys()]) {
    const l = k.toLowerCase();
    if (l.startsWith('x-forwarded-') || l === 'forwarded' || l === 'x-proxy-auth' || l === 'x-proxy-sig' || l === 'x-client-ip') h.delete(k);
  }
  return h;
}

function b64url(b: ArrayBuffer): string {
  let s = '';
  for (const x of new Uint8Array(b)) s += String.fromCharCode(x);
  return btoa(s).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

/**
 * `X-Proxy-Sig` value for one forwarded request; twin of `server/src/web/proxy_sig.rs`.
 * Message `v1\n<t>\n<ip>\n<METHOD>\n<path?query>`, HMAC-SHA256 under the trimmed secret.
 */
export async function signHeader(secret: string, t: number, ip: string, method: string, pathQuery: string): Promise<string> {
  const enc = new TextEncoder();
  const key = await crypto.subtle.importKey('raw', enc.encode(secret.trim()), { name: 'HMAC', hash: 'SHA-256' }, false, ['sign']);
  const sig = await crypto.subtle.sign('HMAC', key, enc.encode(`v1\n${t}\n${ip}\n${method}\n${pathQuery}`));
  return `t=${t};ip=${ip};sig=${b64url(sig)}`;
}

/** Headers for the backend: cleaned, plus the signed header when a secret is set. */
export async function backendHeaders(src: Headers, target: string, method: string, secret?: string, now = Date.now()): Promise<Headers> {
  const h = cleanHeaders(src);
  const s = secret?.trim();
  if (s) {
    const u = new URL(target);
    const ip = (src.get('cf-connecting-ip') ?? '').trim().replace(/[;=\s]/g, '');
    h.set('x-proxy-sig', await signHeader(s, Math.floor(now / 1000), ip, method.toUpperCase(), u.pathname + u.search));
  }
  return h;
}
