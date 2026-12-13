// Pairing input: QR payload `<base_url>#<code>` or a hand-typed address + code. Pure.
export interface PairInput { baseUrl: string; code: string }

/** Cleartext only for `localhost`, `[::1]` or a private IPv4 literal (never a name that merely starts so). */
export function isDevHost(h: string): boolean {
  h = h.toLowerCase();
  if (h === 'localhost' || h === '[::1]') return true;
  const m = /^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/.exec(h);
  if (!m) return false;
  const o = m.slice(1).map(Number);
  if (o.some((n) => n > 255)) return false;
  return o[0] === 127 || o[0] === 10 || (o[0] === 192 && o[1] === 168) || (o[0] === 172 && o[1] >= 16 && o[1] <= 31);
}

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
    s = (isDevHost(s.split(/[/?#]/)[0].replace(/:\d+$/, '')) ? 'http://' : 'https://') + s;
  }
  let u: URL;
  try { u = new URL(s); } catch { return null; }
  if (u.protocol !== 'https:' && u.protocol !== 'http:') return null;
  if (u.protocol === 'http:' && !isDevHost(u.hostname)) return null;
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
