// Label and project pickers (pure): which labels show, tri-state checks over one or more threads,
// the "Create <typed>" row, and the diff that becomes ONE `label` / `project` op.
import type { Op } from '../api/types.ts';

export type Check = 'on' | 'off' | 'mixed';
export interface PickItem { name: string; hue?: number; n?: number }
export interface PickRow extends PickItem { state: Check }

const APP_EXACT = new Set(['to do', 'snoozed', 'muted', 'to be deleted', 'c']);
const APP_PREFIX = ['c/', 'projects/', 'delete/', 'size/'];

/** Labels the app manages (server `is_app_label` + the kinds the `label` op refuses); `dev` = the `[dev] label`. */
export function isAppLabel(name: string, dev?: string): boolean {
  const l = name.trim().toLowerCase();
  if (APP_EXACT.has(l) || APP_PREFIX.some((p) => l.startsWith(p))) return true;
  return !!dev && l === dev.trim().toLowerCase();
}

/** State of one name over the threads' label lists. */
export function stateOf(lists: string[][], name: string): Check {
  if (!lists.length) return 'off';
  const n = lists.filter((l) => l.includes(name)).length;
  return n === 0 ? 'off' : n === lists.length ? 'on' : 'mixed';
}

export const toggle = (s: Check): Check => (s === 'on' ? 'off' : 'on');

/** A typed name made ready to create, or null. */
export function createName(typed: string): string | null {
  const s = typed.trim().replace(/\s+/g, ' ');
  if (!s || s.startsWith('/') || s.endsWith('/')) return null;
  return s;
}

/**
 * Rows for the query: names in `state` (picked here, also new ones) and the known items, app labels
 * hidden; checked / mixed first, then by name. `create` = the typed name when nothing matches it exactly.
 */
export function pickRows(all: PickItem[], state: Record<string, Check>, query: string, dev?: string): { items: PickRow[]; create: string | null } {
  const q = query.trim().toLowerCase();
  const byName = new Map<string, PickItem>();
  for (const it of all) if (!isAppLabel(it.name, dev)) byName.set(it.name, it);
  for (const name of Object.keys(state)) if (!byName.has(name) && !isAppLabel(name, dev)) byName.set(name, { name });
  const rank = (s: Check) => (s === 'on' ? 0 : s === 'mixed' ? 1 : 2);
  const items = [...byName.values()]
    .filter((it) => !q || it.name.toLowerCase().includes(q))
    .map((it) => ({ ...it, state: state[it.name] ?? 'off' }))
    .sort((a, b) => rank(a.state) - rank(b.state) || a.name.localeCompare(b.name));
  const name = createName(query);
  const exists = name !== null && [...byName.keys()].some((k) => k.toLowerCase() === name.toLowerCase());
  const create = name && !exists && !isAppLabel(name, dev) ? name : null;
  return { items, create };
}

/** Names that changed between the opening state and now (mixed left as mixed is no change). */
export function diff(start: Record<string, Check>, now: Record<string, Check>): { add: string[]; remove: string[] } {
  const add: string[] = [];
  const remove: string[] = [];
  for (const [name, s] of Object.entries(now)) {
    const was = start[name] ?? 'off';
    if (s === was) continue;
    if (s === 'on') add.push(name);
    else if (s === 'off') remove.push(name);
  }
  return { add, remove };
}

export function pickOps(op: 'label' | 'project', ids: string[], d: { add: string[]; remove: string[] }): Op[] {
  return d.add.length || d.remove.length ? [{ op, ids, add: d.add, remove: d.remove }] : [];
}
