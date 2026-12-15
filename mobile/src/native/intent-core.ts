// Incoming system URLs (pure). `kmail://pair?s=<base>&c=<CODE>` (Camera on the /security QR,
// "Open on this phone") -> `/connect?s=&c=`, which checks /meta and asks before pairing.
// Everything else passes through unchanged. Never log the URL: it carries a pairing code.

function queryOf(rest: string): Map<string, string> {
  const m = new Map<string, string>();
  for (const part of rest.split('&')) {
    if (!part) continue;
    const i = part.indexOf('=');
    const k = i < 0 ? part : part.slice(0, i);
    if (!m.has(k)) m.set(k, i < 0 ? '' : part.slice(i + 1));
  }
  return m;
}

export function redirectPath(path: string): string {
  const m = /^(?:kmail:\/{0,3}|\/)pair\?(.*)$/i.exec(path);
  if (!m) return path;
  const q = queryOf(m[1].split('#')[0]);
  // values stay URL-encoded exactly as received
  return `/connect?s=${q.get('s') ?? ''}&c=${q.get('c') ?? ''}`;
}
