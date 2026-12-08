// Sidebar agenda: tell the server the browser's time zone, so "Today" is the local day.
// `hx-vals='js:...'` would need eval, which the CSP (`script-src 'self'`) forbids.

export function isAgendaPath(path: string): boolean {
  return path === '/agenda' || path.startsWith('/agenda?');
}

/** `offset` = `Date.getTimezoneOffset()` (minutes; local = UTC - offset). */
export function withTzo(parameters: Record<string, string>, offset: number): void {
  parameters.tzo = String(Math.round(offset));
}

if (typeof document !== 'undefined') document.addEventListener('htmx:configRequest', (e) => {
  const d = (e as CustomEvent).detail as { verb: string; path: string; parameters: Record<string, string> };
  if (d.verb === 'get' && isAgendaPath(d.path)) withTzo(d.parameters, new Date().getTimezoneOffset());
});
