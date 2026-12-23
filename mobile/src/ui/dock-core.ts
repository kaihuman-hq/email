// The floating dock: a pill (compose launcher; on Search the live search field) over a tab bar of the
// root screens. Pure: the tabs and the search route for a query.
export type DockTab = 'today' | 'mail' | 'projects' | 'calendar' | 'search';

export interface TabItem { tab: Exclude<DockTab, 'search'>; href: string; label: string; icon: 'sun' | 'mail' | 'folder' | 'today' }

export const TABS: readonly TabItem[] = [
  { tab: 'today', href: '/today', label: 'Today', icon: 'sun' },
  { tab: 'mail', href: '/list', label: 'Mail', icon: 'mail' },
  { tab: 'projects', href: '/projects', label: 'Projects', icon: 'folder' },
  { tab: 'calendar', href: '/calendar', label: 'Calendar', icon: 'today' },
];

/** Route for a search query; nothing for a blank one. */
export function searchHref(q: string): string | undefined {
  if (!q.trim()) return undefined;
  return `/search?q=${encodeURIComponent(q)}`;
}
