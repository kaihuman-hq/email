// Rule order: move one rule up / down; accessibility actions for the reorder control.
import type { Rule } from '../api/types-triage.ts';

export const sortRules = (rules: readonly Rule[]): Rule[] => [...rules].sort((a, b) => a.position - b.position);

/** Moves rule `id` one place; `position` is its new 1-based rank (for `rules.state`, as the server's
 * `smart_rules::move_to`). Null at the edges or when unknown. */
export function move(rules: readonly Rule[], id: string, dir: -1 | 1): { rules: Rule[]; position: number } | null {
  const l = sortRules(rules);
  const i = l.findIndex((r) => r.id === id);
  const j = i + dir;
  if (i < 0 || j < 0 || j >= l.length) return null;
  [l[i], l[j]] = [l[j], l[i]];
  return { rules: l.map((r, k) => ({ ...r, position: k })), position: j + 1 };
}

export interface A11yAction { name: 'moveUp' | 'moveDown'; label: 'Move up' | 'Move down' }
export function a11yActions(index: number, len: number): A11yAction[] {
  const out: A11yAction[] = [];
  if (index > 0) out.push({ name: 'moveUp', label: 'Move up' });
  if (index >= 0 && index < len - 1) out.push({ name: 'moveDown', label: 'Move down' });
  return out;
}
