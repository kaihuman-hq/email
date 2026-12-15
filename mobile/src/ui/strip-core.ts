// View strip under the Mail title: one pill per main view, in shelf order, Screener first.
// Pure: labels, badges, which pill is active, and the neighbour for prev / next.
import type { Counts, View } from '../api/types.ts';
import { VIEW_TITLE } from './views.ts';

export const STRIP: View[] = ['screener', 'needs-answer', 'waiting', 'feed', 'paper-trail', 'done', 'todos', 'set-aside', 'snoozed'];

export interface StripItem { view: View; label: string; badge?: string; active: boolean; route?: string }

export function badge(n: number | undefined): string | undefined {
  if (!n || n < 1) return undefined;
  return n > 99 ? '99+' : String(n);
}

/** Screener has its own deck screen: its pill counts senders waiting (total) and opens a route. */
export function stripItems(counts: Counts, active: View): StripItem[] {
  return STRIP.map((view) => view === 'screener'
    ? { view, label: VIEW_TITLE[view], badge: badge(counts.screener?.total), active: false, route: '/screener' }
    : { view, label: VIEW_TITLE[view], badge: badge(counts[view]?.unread), active: view === active });
}

/** The list view before (-1) or after (+1) `view` in the strip; the Screener route is not a list. */
export function neighbour(view: View, dir: -1 | 1): View | undefined {
  const lists: View[] = STRIP.filter((v) => v !== 'screener');
  const i = lists.indexOf(view);
  return i < 0 ? undefined : lists[i + dir];
}
