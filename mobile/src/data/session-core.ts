// Start mode of a session (pure). Web: `?demo=1` / `?server=` count only when nothing is stored,
// so a reload of a demo URL after "Leave the demo" stays on Pair; the params are stripped after use.
export type Stored = { kind: 'demo' } | { kind: 'server'; base: string };
export type Start = { kind: 'stored' } | { kind: 'demo' } | { kind: 'server'; base: string } | { kind: 'none' };

const START_KEYS = ['demo', 'server'];

/** `search` = `location.search` ('' on native); `pageBase` = origin that served the web app, if any. */
export function startMode(stored: Stored | null, search: string, pageBase?: string): { start: Start; strip: boolean } {
  const q = new URLSearchParams(search);
  const strip = START_KEYS.some((k) => q.has(k));
  if (stored) return { start: { kind: 'stored' }, strip };
  if (q.get('demo') === '1') return { start: { kind: 'demo' }, strip };
  if (q.has('server')) {
    const base = q.get('server') || pageBase;
    if (base) return { start: { kind: 'server', base }, strip };
  }
  return { start: { kind: 'none' }, strip };
}

/** `search` without the start params (others such as `frame` / `fontScale` stay). */
export function stripStart(search: string): string {
  const q = new URLSearchParams(search);
  for (const k of START_KEYS) q.delete(k);
  const s = q.toString();
  return s ? `?${s}` : '';
}

/** The stored mode record (`kmail.mode`), or null when absent / unreadable. */
export function parseStored(raw: string | null): Stored | null {
  if (!raw) return null;
  try {
    const v = JSON.parse(raw) as { kind?: unknown; base?: unknown };
    if (v.kind === 'demo') return { kind: 'demo' };
    if (v.kind === 'server' && typeof v.base === 'string' && v.base) return { kind: 'server', base: v.base };
  } catch { /* unreadable: start unpaired */ }
  return null;
}
