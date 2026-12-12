// Pairing input: QR payload `<base_url>#<code>` or a hand-typed address + code. Pure.
export interface PairInput { baseUrl: string; code: string }

const CODE = /^[A-Z0-9]{8}$/;

/** "Abcd 1234" / "abcd-1234" -> "ABCD1234" (8 chars), or null. */
export function normaliseCode(raw: string): string | null {
  const c = raw.replace(/[\s-]/g, '').toUpperCase();
  return CODE.test(c) ? c : null;
}

/** "mail.example.com/" -> "https://mail.example.com". http only for loopback / LAN dev hosts. */
export function normaliseBaseUrl(raw: string): string | null {
  let s = raw.trim();
  if (!s) return null;
  if (!/^[a-z][a-z0-9+.-]*:\/\//i.test(s)) {
    const dev = /^(localhost|127\.|10\.|192\.168\.|\[::1\])/i.test(s);
    s = (dev ? 'http://' : 'https://') + s;
  }
  let u: URL;
  try { u = new URL(s); } catch { return null; }
  if (u.protocol !== 'https:' && u.protocol !== 'http:') return null;
  if (u.protocol === 'http:' && !/^(localhost|127\.|10\.|192\.168\.|\[::1\])/i.test(u.hostname)) return null;
  if (u.username || u.password || !u.hostname) return null;
  return (u.origin + u.pathname).replace(/\/+$/, '');
}

/** Scanned QR text `<base_url>#<code>`. */
export function parseQr(text: string): PairInput | null {
  const i = text.lastIndexOf('#');
  if (i < 0) return null;
  const baseUrl = normaliseBaseUrl(text.slice(0, i));
  const code = normaliseCode(text.slice(i + 1));
  return baseUrl && code ? { baseUrl, code } : null;
}

/** Hand-typed address and code. */
export function parseManual(address: string, code: string): PairInput | null {
  const baseUrl = normaliseBaseUrl(address);
  const c = normaliseCode(code);
  return baseUrl && c ? { baseUrl, code: c } : null;
}
