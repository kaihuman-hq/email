// Rule editor form state: Rule <-> form <-> RuleInput, with validation.
import type { Rule, RuleAction, RuleInput } from '../api/types-manage.ts';
import { decode, encode, valueless, type UiCond } from './rule-text-core.ts';

export interface EditorForm {
  name: string; enabled: boolean; match: 'all' | 'any'; conds: UiCond[]; acts: RuleAction[];
}

export const blank = (): EditorForm => ({ name: '', enabled: true, match: 'all', conds: [], acts: [] });

export const fromRule = (r: Rule): EditorForm => ({
  name: r.name, enabled: r.enabled, match: r.conditions.match,
  conds: r.conditions.conditions.map(decode), acts: r.actions.map((a) => ({ ...a })),
});

/** A regex condition is shown, not edited, on the phone. */
export const isAdvanced = (c: UiCond): boolean => c.op === 'regex';
export const canEdit = (f: EditorForm): boolean => !f.conds.some(isAdvanced);

export function toInput(f: EditorForm): { ok: true; input: RuleInput } | { ok: false; error: string } {
  if (!f.name.trim()) return { ok: false, error: 'Give the rule a name' };
  if (!f.conds.length) return { ok: false, error: 'Add a condition' };
  for (const c of f.conds) {
    if (!valueless(c.op) && !c.value.trim()) return { ok: false, error: 'Fill in the condition' };
  }
  if (!f.acts.length) return { ok: false, error: 'Add an action' };
  for (const a of f.acts) {
    if (a.type === 'delete_after' && !(a.days >= 1)) return { ok: false, error: 'Days must be 1 or more' };
    if ((a.type === 'add_label' || a.type === 'remove_label') && !a.label.trim()) return { ok: false, error: 'Choose a label' };
  }
  return {
    ok: true,
    input: { name: f.name.trim(), enabled: f.enabled, conditions: { match: f.match, conditions: f.conds.map(encode) }, actions: f.acts },
  };
}
