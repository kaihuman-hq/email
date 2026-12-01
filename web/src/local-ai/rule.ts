// Plain words -> smart rule (docs/workflow-api.md, "Smart rules"). Pure: prompt, JSON schema and
// `normalize`, which turns whatever the model returned into a rule the editor and server accept
// (or null). Nothing here touches the DOM or the network.

export const FIELDS = ['from', 'to', 'subject', 'list_id', 'header', 'group_key', 'has_label'] as const;
export const OPS = ['contains', 'equals', 'regex'] as const;
export const CONTAINERS = ['screener', 'needs-answer', 'waiting', 'feed', 'paper-trail', 'done'] as const;
export const ACTION_TYPES = ['add_label', 'remove_label', 'archive', 'move', 'mark_read', 'set_needs_action', 'move_to_dev'] as const;

export interface RuleCond { field: string; op: string; value: string; header?: string; negate?: boolean }
export interface RuleAct { type: string; label?: string; container?: string; value?: boolean }
export interface RuleDraft {
  name: string;
  enabled: boolean;
  conditions: { match: 'all' | 'any'; conditions: RuleCond[] };
  actions: RuleAct[];
}

export const RULE_SYSTEM = [
  'You turn a description of an email filter into a rule. Output JSON only.',
  'Conditions test one field of an incoming message: from (sender address or name), to (To/Cc), subject, list_id (mailing list id),',
  'header (needs "header", the header name), group_key (stack key such as github:owner/repo), has_label (a label already on the thread).',
  'op is contains (default), equals or regex; set negate true for "not". Values are short, lowercase, literal text taken from the description (a domain like "@news.com" or a phrase).',
  'match is "all" when every condition must hold, "any" when one is enough.',
  'Actions: add_label / remove_label (with label), archive, move (with container), mark_read, set_needs_action (value true or false), move_to_dev.',
  'Only use what the description asks for. Do not invent conditions or actions. Give the rule a short name.',
].join(' ');

/** Prompt text for one description. */
export const rulePrompt = (text: string, labels: string[]): string =>
  `${labels.length ? `Existing labels: ${labels.join(', ')}\n` : ''}Description: ${text.trim()}`;

/** JSON schema for `responseConstraint`; `label` is an enum of existing labels when there are any. */
export function ruleSchema(labels: string[]): Record<string, unknown> {
  const label = labels.length ? { type: 'string', enum: labels } : { type: 'string', maxLength: 60 };
  return {
    type: 'object',
    properties: {
      name: { type: 'string', maxLength: 60 },
      match: { type: 'string', enum: ['all', 'any'] },
      conditions: {
        type: 'array', minItems: 1, maxItems: 6,
        items: {
          type: 'object',
          properties: {
            field: { type: 'string', enum: [...FIELDS] },
            op: { type: 'string', enum: [...OPS] },
            value: { type: 'string', maxLength: 120 },
            header: { type: 'string', maxLength: 60 },
            negate: { type: 'boolean' },
          },
          required: ['field', 'op', 'value'],
        },
      },
      actions: {
        type: 'array', minItems: 1, maxItems: 5,
        items: {
          type: 'object',
          properties: {
            type: { type: 'string', enum: [...ACTION_TYPES] },
            label,
            container: { type: 'string', enum: [...CONTAINERS] },
            value: { type: 'boolean' },
          },
          required: ['type'],
        },
      },
    },
    required: ['name', 'match', 'conditions', 'actions'],
  };
}

const str = (v: unknown, max: number): string => (typeof v === 'string' ? v.trim().slice(0, max) : '');
const isIn = <T extends string>(list: readonly T[], v: unknown): v is T => typeof v === 'string' && (list as readonly string[]).includes(v);
const obj = (v: unknown): Record<string, unknown> | null => (v && typeof v === 'object' && !Array.isArray(v) ? (v as Record<string, unknown>) : null);

function regexOk(v: string): boolean {
  try { new RegExp(v, 'i'); return true; } catch { return false; }
}

function cond(raw: unknown): RuleCond | null {
  const o = obj(raw);
  if (!o || !isIn(FIELDS, o.field)) return null;
  const value = str(o.value, 200);
  if (!value) return null;
  const op = isIn(OPS, o.op) ? o.op : 'contains';
  if (op === 'regex' && !regexOk(value)) return null;
  const c: RuleCond = { field: o.field, op, value };
  if (o.field === 'header') {
    const header = str(o.header, 60);
    if (!/^[A-Za-z0-9-]+$/.test(header)) return null;
    c.header = header;
  }
  if (o.negate === true) c.negate = true;
  return c;
}

function act(raw: unknown, labels: string[]): RuleAct | null {
  const o = obj(raw);
  if (!o || !isIn(ACTION_TYPES, o.type)) return null;
  switch (o.type) {
    case 'add_label':
    case 'remove_label': {
      const want = str(o.label, 60).toLowerCase();
      if (!want) return null;
      if (!labels.length) return { type: o.type, label: str(o.label, 60) };
      const known = labels.find((l) => l.toLowerCase() === want); // only existing labels
      return known ? { type: o.type, label: known } : null;
    }
    case 'move':
      return isIn(CONTAINERS, o.container) ? { type: 'move', container: o.container } : null;
    case 'set_needs_action':
      return { type: 'set_needs_action', value: o.value !== false };
    default:
      return { type: o.type };
  }
}

/**
 * Model output -> editor-ready rule. Drops invalid conditions and actions, defaults `match` to
 * "all", `op` to "contains" and the name to the first condition; null when no condition or no
 * action survives.
 */
export function normalize(raw: unknown, labels: string[] = []): RuleDraft | null {
  const o = obj(raw);
  if (!o) return null;
  const list = (v: unknown): unknown[] => (Array.isArray(v) ? v : []);
  const conditions = list(o.conditions).map(cond).filter((c): c is RuleCond => !!c);
  const seen = new Set<string>();
  const actions = list(o.actions).map((a) => act(a, labels)).filter((a): a is RuleAct => {
    if (!a) return false;
    const k = JSON.stringify(a);
    return !seen.has(k) && !!seen.add(k);
  });
  if (!conditions.length || !actions.length) return null;
  return {
    name: str(o.name, 60) || `${conditions[0]!.field} ${conditions[0]!.value}`.slice(0, 60),
    enabled: true,
    conditions: { match: o.match === 'any' ? 'any' : 'all', conditions },
    actions,
  };
}
