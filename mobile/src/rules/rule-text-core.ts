// Plain-language side of the rule editor (port of web/src/rule-text.ts): op names, the "From domain"
// shortcut and the one-sentence summary. Pure.
import type { RuleCond, RuleField } from '../api/types-manage.ts';
import type { RuleAction } from '../api/types-triage.ts';

export type UiField = RuleField | 'from_domain';
export type UiCond = Omit<RuleCond, 'field'> & { field: UiField };

/** `[select value, label]`; a leading `!` means `negate`. Regex is last, under "Advanced". */
export const PLAIN_OPS: [string, string][] = [
  ['contains', 'contains'], ['!contains', "doesn't contain"],
  ['starts_with', 'starts with'], ['!starts_with', "doesn't start with"],
  ['ends_with', 'ends with'], ['!ends_with', "doesn't end with"],
  ['equals', 'is exactly'], ['!equals', 'is not'],
  ['is_empty', 'is empty'], ['not_empty', 'is not empty'],
];
export const ADVANCED_OPS: [string, string][] = [['regex', 'matches pattern (regex)'], ['!regex', "doesn't match pattern"]];
export const DOMAIN_OPS: [string, string][] = [['equals', 'is'], ['!equals', 'is not']];

export const FIELDS: [UiField, string][] = [
  ['from', 'From'], ['from_domain', 'From domain'], ['to', 'To / Cc'], ['subject', 'Subject'],
  ['list_id', 'Mailing list (List-ID)'], ['header', 'Header'], ['group_key', 'Stack'], ['has_label', 'Label'],
];

/** Ops that take no value. */
export const valueless = (op: string): boolean => /^!?(is_empty|not_empty)$/.test(op);

const bare = (d: string) => d.trim().replace(/^@/, '');

/** UI condition (field may be `from_domain`) to the stored shape. */
export function encode(c: UiCond): RuleCond {
  if (c.field !== 'from_domain') return c as RuleCond;
  const out: RuleCond = { field: 'from', op: 'ends_with', value: `@${bare(c.value)}` };
  if (c.negate) out.negate = true;
  return out;
}

/** Stored condition to the UI shape: `From ends with @x` shows as `From domain is x`. */
export function decode(c: RuleCond): UiCond {
  if (c.field === 'from' && c.op === 'ends_with' && c.value.startsWith('@') && c.value.length > 1) {
    const out: UiCond = { field: 'from_domain', op: 'equals', value: c.value.slice(1) };
    if (c.negate) out.negate = true;
    return out;
  }
  return c;
}

const fieldName = (c: UiCond): string =>
  c.field === 'header' ? `header ${c.header ?? ''}`.trim() : (FIELDS.find(([k]) => k === c.field)?.[1] ?? c.field);

/** The label of op + negate, e.g. negated starts_with -> "doesn't start with". */
export function opLabel(c: UiCond): string {
  const key = (c.negate ? '!' : '') + (c.op ?? 'contains');
  if (c.field === 'from_domain') return DOMAIN_OPS.find(([k]) => k === key)?.[1] ?? 'is';
  if (c.negate && (c.op === 'is_empty' || c.op === 'not_empty')) return c.op === 'is_empty' ? 'is not empty' : 'is empty';
  // the server's `not_contains` op is the same as negated contains
  if (c.op === 'not_contains') return c.negate ? 'contains' : "doesn't contain";
  return [...PLAIN_OPS, ...ADVANCED_OPS].find(([k]) => k === key)?.[1] ?? key;
}

export function describeCond(c: UiCond): string {
  const head = `${fieldName(c)} ${opLabel(c)}`;
  return valueless(c.op ?? '') ? head : `${head} “${c.value}”`;
}

const where: Record<string, string> = {
  'needs-answer': 'Needs answer', waiting: 'Waiting', feed: 'Feed', 'paper-trail': 'Records', done: 'Done', screener: 'Screener',
};

export function describeAct(a: RuleAction): string {
  switch (a.type) {
    case 'add_label': return `add label “${a.label ?? ''}”`;
    case 'remove_label': return `remove label “${a.label ?? ''}”`;
    case 'archive': return 'move it to Done';
    case 'move': return `move it to ${where[a.container ?? ''] ?? a.container ?? ''}`;
    case 'mark_read': return 'mark it read';
    case 'move_to_dev': return 'move it to Dev';
    case 'set_needs_action': return a.value === false ? 'clear the “needs you” flag' : 'flag it “needs you”';
    case 'delete': return 'delete it';
    case 'delete_after': return `delete it after ${a.days === 1 ? '1 day' : `${a.days ?? 0} days`}`;
    default: return (a as { type: string }).type;
  }
}

const list = (xs: string[], word: string): string =>
  xs.length < 2 ? (xs[0] ?? '') : `${xs.slice(0, -1).join(', ')} ${word} ${xs[xs.length - 1]}`;

/** "When From starts with “news@” and Subject contains “digest”, add label “News” and move it to Done." */
export function sentence(mode: string, conds: UiCond[], acts: RuleAction[]): string {
  const cs = conds.filter((c) => valueless(c.op ?? '') || c.value.trim()).map(describeCond);
  const as = acts.map(describeAct);
  if (!cs.length) return 'Add a condition to describe the rule.';
  const when = `When ${list(cs, mode === 'any' ? 'or' : 'and')}`;
  return as.length ? `${when}, ${list(as, 'and')}.` : `${when}, …`;
}
