// The More sheet (top action space `⋯`): one row per screen the dock has no button for, Settings too. WP-M4 owns this file:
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
  { key: 'activity', label: 'Activity', icon: 'activity', route: '/activity', ready: true },
  { key: 'projects', label: 'Projects', icon: 'projects', route: '/projects', ready: true },
  { key: 'labels', label: 'Labels', icon: 'labels', route: '/labels', ready: true },
  { key: 'rules', label: 'Rules', icon: 'rules', route: '/rules', ready: true },
  { key: 'sent', label: 'Sent', icon: 'sent', route: '/list?view=sent', ready: true },
  { key: 'outbox', label: 'Outbox & drafts', icon: 'outbox', route: '/outbox', ready: true },
  { key: 'calendar', label: 'Calendar', icon: 'calendar', route: '/calendar', ready: true },
  { key: 'spam', label: 'Spam', icon: 'spam', route: '/list?view=spam', ready: true },
  { key: 'trash', label: 'Trash', icon: 'trash', route: '/list?view=trash', ready: true },
  { key: 'settings', label: 'Settings', icon: 'settings', route: '/settings', ready: true },
];

/** Screen-reader label: "Outbox & drafts, 2 failed"; rows not built yet read "…, coming soon". */
export function rowLabel(row: MoreRow): string {
  if (!row.ready) return `${row.label}, coming soon`;
  return row.badge ? `${row.label}, ${row.badge} failed` : row.label;
}

let failed = 0;
/** Failed sends, kept by useOutbox; the More sheet reads it as the default badge. */
export function setFailedSends(n: number): void { failed = Math.max(0, n); }
export function failedSends(): number { return failed; }

/** Rows to show; Outbox & drafts carries the failed-send badge. `counts` = the last home counts (unused so far). */
export function moreRows(_counts?: Record<string, { total: number; unread: number }>, failedCount: number = failedSends()): readonly MoreRow[] {
  if (failedCount <= 0) return MORE_ROWS;
  return MORE_ROWS.map((r) => (r.key === 'outbox' ? { ...r, badge: failedCount } : r));
}
