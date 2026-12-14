// The More sheet (Dock `⋯`): one row per screen the Dock has no tab for. WP-M4 owns this file:
// it flips `ready` as its screens land and fills `badge` (failed sends) for Outbox & drafts.
export interface MoreRow {
  key: string;
  label: string;
  /** Glyph name for the row (WP-M4 draws them). */
  icon: string;
  route: string;
  ready: boolean;
  badge?: number;
}

export const MORE_ROWS: readonly MoreRow[] = [
  { key: 'activity', label: 'Activity', icon: 'activity', route: '/activity', ready: false },
  { key: 'projects', label: 'Projects', icon: 'projects', route: '/projects', ready: false },
  { key: 'labels', label: 'Labels', icon: 'labels', route: '/labels', ready: false },
  { key: 'rules', label: 'Rules', icon: 'rules', route: '/rules', ready: false },
  { key: 'outbox', label: 'Outbox & drafts', icon: 'outbox', route: '/outbox', ready: false },
  { key: 'calendar', label: 'Calendar', icon: 'calendar', route: '/calendar', ready: false },
  { key: 'spam', label: 'Spam', icon: 'spam', route: '/list?view=spam', ready: false },
  { key: 'trash', label: 'Trash', icon: 'trash', route: '/list?view=trash', ready: false },
  { key: 'settings', label: 'Settings', icon: 'settings', route: '/settings', ready: true },
];

/** Screen-reader label: "Outbox & drafts, 2 failed"; rows not built yet read "…, coming soon". */
export function rowLabel(row: MoreRow): string {
  if (!row.ready) return `${row.label}, coming soon`;
  return row.badge ? `${row.label}, ${row.badge} failed` : row.label;
}

/** Rows to show; `counts` = the last home counts (WP-M4 derives badges from its data here). */
export function moreRows(_counts?: Record<string, { total: number; unread: number }>): readonly MoreRow[] {
  return MORE_ROWS;
}
