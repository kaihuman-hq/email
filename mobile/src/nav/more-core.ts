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
  { key: 'sweep', label: 'Sweep', icon: 'sweep', route: '/sweep', ready: true },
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

// ---- Left drawer (mobile5): the More rows grouped by purpose, view tiles with counts, layout numbers.

export interface DrawerGroup { key: string; title: string; rows: MoreRow[] }

/** Tool groups under the view tiles; Settings sits in the account header and at the foot. */
export const DRAWER_GROUPS: readonly { key: string; title: string; keys: readonly string[] }[] = [
  { key: 'organize', title: 'Organize', keys: ['projects', 'labels', 'rules'] },
  { key: 'review', title: 'Review', keys: ['sweep', 'sent', 'outbox', 'activity', 'calendar'] },
  { key: 'cleanup', title: 'Clean up', keys: ['spam', 'trash'] },
];

/** The rows of each group, in group order, with the badge from `rows` (moreRows()). */
export function drawerGroups(rows: readonly MoreRow[] = moreRows()): DrawerGroup[] {
  const by = new Map(rows.map((r) => [r.key, r]));
  return DRAWER_GROUPS.map((g) => ({ key: g.key, title: g.title, rows: g.keys.map((k) => by.get(k)).filter((r): r is MoreRow => !!r) }));
}

export interface ViewTile { view: string; label: string; route: string; total: number; unread: number; big: boolean }

/** Mail view tiles: Screener + Needs answer big (the two that need you), six small (two rows of three). Done stays in the view strip. */
export const DRAWER_VIEWS: readonly { view: string; label: string }[] = [
  { view: 'screener', label: 'Screener' }, { view: 'needs-answer', label: 'Needs answer' },
  { view: 'waiting', label: 'Waiting' }, { view: 'feed', label: 'Feed' }, { view: 'paper-trail', label: 'Records' },
  { view: 'todos', label: 'To do' }, { view: 'set-aside', label: 'Set aside' }, { view: 'snoozed', label: 'Snoozed' },
];

export function viewTiles(counts?: Record<string, { total: number; unread: number }>): ViewTile[] {
  return DRAWER_VIEWS.map(({ view, label }, i) => ({
    view, label, big: i < 2,
    route: view === 'screener' ? '/screener' : `/list?view=${view}`,
    total: Math.max(0, counts?.[view]?.total ?? 0), unread: Math.max(0, counts?.[view]?.unread ?? 0),
  }));
}

/** "Needs answer, 3 unread" / "Screener, 4 waiting" / "Feed, 120" / "Done". */
export function tileLabel(t: ViewTile): string {
  if (t.view === 'screener') return t.total ? `${t.label}, ${t.total} waiting` : t.label;
  if (t.unread) return `${t.label}, ${t.unread} unread`;
  return t.total ? `${t.label}, ${t.total}` : t.label;
}

/** The big figure on a tile: senders waiting for Screener, else unread, else total; "99+" over 99. */
export function tileFigure(t: ViewTile): string {
  const n = t.view === 'screener' ? t.total : t.unread || t.total;
  return n > 99 ? '99+' : String(n);
}

/** Drawer width: most of a phone, never wider than 420 pt, always a 56 pt strip of screen to tap. */
export function drawerWidth(screen: number): number {
  return Math.max(260, Math.min(420, Math.round(screen * 0.88), screen - 56));
}
