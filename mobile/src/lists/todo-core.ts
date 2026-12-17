// Pure rules for the To do section on top of the Mail list (no React Native imports).
import type { Item, Thread, View } from '../api/types.ts';

/** Compact rows shown before "All N". */
export const TODO_CAP = 3;

export interface TodoSection {
  title: string;
  /** All to-dos (server total, else the loaded rows). */
  count: number;
  rows: Thread[];
  /** To-dos not shown as rows (the "All N" link opens the To do view). */
  more: number;
}

/**
 * The section for `view`, or null: hidden in the To do view itself, before the list loads and when
 * there is nothing to do. `collapsed` keeps the title and count, no rows.
 */
export function todoSection(view: View, items: Item[] | undefined, total: number | undefined, collapsed = false): TodoSection | null {
  if (view === 'todos' || !items) return null;
  const todos = items.filter((i): i is Thread => i.t === 'thread' && i.state.todo);
  const count = Math.max(total ?? 0, todos.length);
  if (count === 0) return null;
  const rows = collapsed ? [] : todos.slice(0, TODO_CAP);
  return { title: 'To do', count, rows, more: collapsed ? 0 : Math.max(0, count - rows.length) };
}
