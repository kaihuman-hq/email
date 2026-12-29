// v21 first load: `theme-init.js` (render-blocking, tiny) starts the first list and sidebar requests
// while app.js still loads, and leaves the promises on `window.__boot`. main.ts swaps the answers in.
// `startUrl` is the TypeScript twin of `__bootUrl` in `public/theme-init.js` (boot-core.test.ts keeps
// the two equal); a boot URL main.ts would not request itself is never used.

/** Hash names of list views other than containers (same table as `filters.ts` NAMED). */
export const NAMED: Record<string, string> = {
  overview: '/overview', home: '/home', today: '/today', zen: '/zen', 'needs-you': '/view/needs-action', label: '/view/label', search: '/search',
  spam: '/spam', 'set-aside': '/view/set-aside', snoozed: '/view/snoozed', dev: '/dev', categories: '/categories',
  todos: '/view/todos', proposed: '/view/proposed', calendar: '/calendar', settings: '/settings', projects: '/projects', sweep: '/sweep',
};
const CONTAINERS = /^(screener|needs-answer|waiting|feed|paper-trail|done)$/;

export type Store = { get(k: string): string | null };

/** List URL for a hash (`#feed?f=unread`, `#zen-feed`); null = not a list view. */
export function listFromHash(hash: string): string | null {
  const h = hash.startsWith('#zen-') ? `#${hash.slice(5)}` : hash;
  const m = /^#([a-z-]+)(\?.*)?$/.exec(h);
  if (!m) return null;
  const name = m[1]!;
  const query = m[2] ?? '';
  const path = NAMED[name] ?? (CONTAINERS.test(name) ? `/containers/${name}` : null);
  if (!path || (path === '/view/label' && !query.includes('label='))) return null;
  return path + query;
}

/**
 * The first list request main.ts will make: hash, else `pref:start`, else the overview on wide screens
 * (`overview-first`), else Needs answer; plus the per-view filters remembered in this tab (`list-filters`).
 */
export function startUrl(hash: string, local: Store, session: Store, width: number): string | null {
  let h = hash;
  if (!h) {
    const s = local.get('pref:start');
    if (s && s !== 'needs-answer') h = `#${s}`;
  }
  let url: string | null;
  if (h) url = listFromHash(h);
  else url = local.get('overview-first') === '1' && width >= 1600 ? '/overview' : '/containers/needs-answer';
  if (!url) return null;
  const u = new URL(url, 'http://x');
  if (u.pathname === '/search' || u.searchParams.has('f')) return url;
  let mem: Record<string, string> = {};
  try { mem = JSON.parse(session.get('list-filters') ?? '{}') as Record<string, string>; } catch { /* none */ }
  const key = u.pathname === '/view/label' ? `/view/label?label=${u.searchParams.get('label') ?? ''}` : u.pathname;
  const f = mem[key];
  if (!f) return url;
  return `${url}${u.search ? '&' : '?'}f=${encodeURIComponent(f)}`;
}

/** `window.__boot`: list / sidebar body text, null when the request failed or was not a 200. */
export type Boot = {
  url: string; list: Promise<string | null>; sidebar: Promise<string | null>;
  /** theme-init.js already put the rows in (before app.js ran); `taken`: main.ts owns `#list` now. */
  filled?: boolean; taken?: boolean;
  /** The answer was the copy on the device (service worker, `X-Boot`): ask the network next. */
  copy?: { list?: boolean; sidebar?: boolean };
};

/** Path + query without `f` (htmx adds the remembered `f` itself, so it is compared apart). */
const bare = (url: string): string => {
  const u = new URL(url, 'http://x');
  u.searchParams.delete('f');
  return u.pathname + u.search;
};

/** Whether a boot list request is the list main.ts wants (`f` came from the same tab memory). */
export const sameList = (boot: Boot | undefined, wanted: string): boolean => !!boot && bare(boot.url) === bare(wanted);

/** Body of a boot answer: null when it failed or was not a 200 (the caller requests again). */
export async function bootText(p: Promise<string | null> | undefined): Promise<string | null> {
  if (!p) return null;
  try {
    const t = await p;
    return typeof t === 'string' ? t : null;
  } catch {
    return null;
  }
}
