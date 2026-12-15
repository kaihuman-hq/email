// The last root tab (Today / Mail) the Dock was shown on: the fallback of Search, Clear, Screener
// and Compose when they were opened directly. In memory only (a reload starts at Today).
import { rootTab } from './back-core.ts';

let last: string | null = null;

export function setLastTab(href: string | null): void {
  if (href) last = href;
}

export function lastTab(): string {
  return rootTab(last);
}
