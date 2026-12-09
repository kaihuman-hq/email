// Sidebar agenda: tell the server the browser's time zone, so "Today" is the local day.
// `hx-vals='js:...'` would need eval, which the CSP (`script-src 'self'`) forbids.

export function isAgendaPath(path: string): boolean {
  return path === '/agenda' || path.startsWith('/agenda?');
}

/** Drop every `tzo` from a path's query (htmx appends the parameter itself, so a second one would be a 400). */
export function stripTzo(path: string): string {
  const q = path.indexOf('?');
  if (q < 0) return path;
  const kept = path.slice(q + 1).split('&').filter((kv) => kv !== '' && kv.split('=')[0] !== 'tzo');
  return kept.length ? `${path.slice(0, q)}?${kept.join('&')}` : path.slice(0, q);
}

/** `offset` = `Date.getTimezoneOffset()` (minutes; local = UTC - offset). */
export function withTzo(parameters: Record<string, string>, offset: number): void {
  parameters.tzo = String(Math.round(offset));
}

if (typeof document !== 'undefined') document.addEventListener('htmx:configRequest', (e) => {
  const d = (e as CustomEvent).detail as { verb: string; path: string; parameters: Record<string, string> };
  if (d.verb === 'get' && isAgendaPath(d.path)) {
    d.path = stripTzo(d.path);
    withTzo(d.parameters, new Date().getTimezoneOffset());
  }
});
