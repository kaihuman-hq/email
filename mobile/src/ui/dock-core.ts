// The dock: one Today / Mail toggle at the left (it shows where it goes), a search field in the
// middle, compose at the right. Pure: what the toggle shows and the search route for a query.
export type DockTab = 'today' | 'mail' | 'search';

export interface Toggle { icon: 'mail' | 'today' | 'close'; label: string; href?: string }

/** On Today the toggle goes to Mail, on Mail to Today; on Search it closes the search (goBack). */
export function toggleFor(active: DockTab): Toggle {
  if (active === 'today') return { icon: 'mail', label: 'Mail', href: '/list' };
  if (active === 'mail') return { icon: 'today', label: 'Today', href: '/today' };
  return { icon: 'close', label: 'Close search' };
}

/** Route for text typed into the dock field outside Search; nothing for a blank field. */
export function searchHref(q: string): string | undefined {
  if (!q.trim()) return undefined;
  return `/search?q=${encodeURIComponent(q)}`;
}
