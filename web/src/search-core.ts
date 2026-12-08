// Pure decisions of the search box (v21 WP-C): recent list navigation, whether to record a query,
// and what a key does in the box.

export type BoxAction = 'none' | 'select-all' | 'focus-list' | 'recent-move' | 'recent-pick' | 'recent-hide';

export interface BoxState {
  hintsOpen: boolean; // operator hint popover shown (it handles its own keys)
  hintSel: number;
  recentOpen: boolean;
  recentSel: number;
  recentN: number;
}

/** Next selection in a list of n; -1 = none (the box itself). */
export function recentStep(sel: number, n: number, key: string): number {
  if (n <= 0) return -1;
  if (key === 'ArrowDown') return sel + 1 >= n ? -1 : sel + 1;
  return sel < 0 ? n - 1 : sel - 1;
}

/** Record a query once, and only a real one. */
export function shouldRecord(q: string, lastRecorded: string): boolean {
  const t = q.trim();
  return t.length >= 2 && t !== lastRecorded.trim();
}

export function boxAction(key: string, s: BoxState): BoxAction {
  if (key === '/') return 'select-all';
  if (s.hintsOpen) return 'none';
  if (s.recentOpen && s.recentN > 0) {
    if (key === 'ArrowDown' || key === 'ArrowUp') return 'recent-move';
    if (key === 'Enter') return s.recentSel >= 0 ? 'recent-pick' : 'focus-list';
    if (key === 'Escape') return 'recent-hide';
    return 'none';
  }
  if (key === 'Enter' || key === 'ArrowDown') return 'focus-list';
  return 'none';
}
