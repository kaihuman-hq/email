// Where a Close / Cancel goes. Pure: back.ts applies it with the router.
export type BackStep = { kind: 'back' } | { kind: 'replace'; href: string };

/** Pop when there is a screen below; else (opened directly, reload, deep link, push tap) replace with `fallback`. */
export function backTarget(canGoBack: boolean, fallback: string): BackStep {
  return canGoBack ? { kind: 'back' } : { kind: 'replace', href: fallback };
}

const ROOTS = ['/today', '/list', '/projects', '/calendar'];

/** The last root tab the Dock showed, `/today` when none (or anything else) is known. */
export function rootTab(last: string | null | undefined): string {
  return last && ROOTS.includes(last) ? last : '/today';
}

/** Dock tab -> the root href it remembers; Search is not a root (it has no Dock). */
export function tabOf(tab: 'today' | 'mail' | 'projects' | 'calendar' | 'search'): string | null {
  return tab === 'search' ? null : tab === 'mail' ? '/list' : `/${tab}`;
}
