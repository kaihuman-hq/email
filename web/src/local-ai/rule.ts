// Plain words -> smart rule (docs/workflow-api.md, "Smart rules"). Pure: request builder (compact
// output format, few tokens), `normalize` (model output -> rule the editor and server accept, or
// null) and `compact` (rule -> the same compact format, for refining). No DOM, no network.

export const FIELDS = ['from', 'to', 'subject', 'list_id', 'header', 'group_key', 'has_label'] as const;
export const OPS = ['contains', 'equals', 'regex', 'starts_with', 'ends_with', 'not_contains', 'is_empty', 'not_empty'] as const;
export const CONTAINERS = ['screener', 'needs-answer', 'waiting', 'feed', 'paper-trail', 'done'] as const;
export const ACTION_TYPES = ['add_label', 'remove_label', 'archive', 'move', 'mark_read', 'set_needs_action', 'move_to_dev', 'delete', 'delete_after'] as const;
const MAX_DAYS = 3650;

export interface RuleCond { field: string; op: string; value: string; header?: string; negate?: boolean }
export interface RuleAct { type: string; label?: string; container?: string; value?: boolean; days?: number }
export interface RuleDraft {
  name: string;
  enabled: boolean;
  conditions: { match: 'all' | 'any'; conditions: RuleCond[] };
  actions: RuleAct[];
}

const SYSTEM = [
  'Rule JSON: {"n":name,"m":"all"|"any","c":[[field,op,value]],"a":[actions]}.',
  ' field: from to subject list stack label domain header:Name.',
  ' op: contains equals regex starts_with ends_with not_contains is_empty not_empty; "!" negates.',
  ' a: label:X unlabel:X archive read move:done|feed|waiting|needs-answer|paper-trail|screener needs !needs dev delete delete:DAYS.',
  ' Use only what the text asks; values: short literal text.',
  ' Ex: archive @a.com -> {"n":"a.com","m":"all","c":[["domain","equals","a.com"]],"a":["archive"]}',
].join('');
export const RULE_SYSTEM = SYSTEM;

const MAX_LABELS = 8;
const words = (s: string): string[] => s.toLowerCase().split(/[^a-z0-9]+/).filter(Boolean);

function relevant(text: string, labels: string[]): string[] {
  const low = text.toLowerCase();
  const tw = words(text);
  const out = labels.filter((l) => {
    const ll = l.toLowerCase().trim();
    if (!ll) return false;
    if (low.includes(ll)) return true;
    return words(l).some((w) => tw.includes(w) || tw.some((t) => t.length >= 3 && w.startsWith(t)));
  });
  return out.slice(0, MAX_LABELS);
}

const FIELD_TOKEN: Record<string, string> = { list_id: 'list', group_key: 'stack', has_label: 'label' };

function encodeCond(c: RuleCond): unknown[] {
  const bang = c.negate ? '!' : '';
  if (c.field === 'from' && c.op === 'ends_with' && c.value.startsWith('@')) return ['domain', `${bang}equals`, c.value.slice(1)];
  const f = c.field === 'header' ? `header:${c.header ?? ''}` : (FIELD_TOKEN[c.field] ?? c.field);
  const t: unknown[] = [f, `${bang}${c.op}`];
  if (c.op !== 'is_empty' && c.op !== 'not_empty') t.push(c.value);
  return t;
}

function encodeAct(a: RuleAct): string {
  switch (a.type) {
    case 'add_label': return `label:${a.label ?? ''}`;
    case 'remove_label': return `unlabel:${a.label ?? ''}`;
    case 'archive': return 'archive';
    case 'mark_read': return 'read';
    case 'move': return `move:${a.container ?? ''}`;
    case 'set_needs_action': return a.value === false ? '!needs' : 'needs';
    case 'delete': return 'delete';
    case 'delete_after': return `delete:${a.days ?? 0}`;
    default: return 'dev';
  }
}

/** Rule -> the compact model format. */
export function compact(d: RuleDraft): { n: string; m: string; c: unknown[][]; a: string[] } {
  return { n: d.name, m: d.conditions.match, c: d.conditions.conditions.map(encodeCond), a: d.actions.map(encodeAct) };
}

export interface RuleRequest { system: string; prompt: string; schema: Record<string, unknown> }

export function ruleRequest(text: string, labels: string[], prev?: RuleDraft): RuleRequest {
  const t = text.trim();
  const rel = relevant(t, labels);
  const prompt =
    (rel.length ? `Labels: ${rel.join(', ')}\n` : '') +
    (prev ? `Rule: ${JSON.stringify(compact(prev))}\nChange: ${t}` : `Text: ${t}`);
  const schema = {
    type: 'object',
    properties: {
      n: { type: 'string', maxLength: 60 },
      m: { type: 'string', enum: ['all', 'any'] },
      c: { type: 'array', minItems: 1, maxItems: 6, items: { type: 'array', minItems: 1, maxItems: 3, items: { type: 'string' } } },
      a: { type: 'array', minItems: 1, maxItems: 5, items: { type: 'string', maxLength: 70 } },
    },
    required: ['n', 'm', 'c', 'a'],
  };
  return { system: SYSTEM, prompt, schema };
}

export const rulePrompt = (text: string, labels: string[]): string => ruleRequest(text, labels).prompt;
export const ruleSchema = (_labels: string[]): Record<string, unknown> => ruleRequest('', []).schema;

const str = (v: unknown, max: number): string => (typeof v === 'string' ? v.trim().slice(0, max) : '');
const isIn = <T extends string>(list: readonly T[], v: unknown): v is T => typeof v === 'string' && (list as readonly string[]).includes(v);
const obj = (v: unknown): Record<string, unknown> | null => (v && typeof v === 'object' && !Array.isArray(v) ? (v as Record<string, unknown>) : null);
const VALUELESS = new Set(['is_empty', 'not_empty']);
const TOKEN_FIELD: Record<string, string> = { list: 'list_id', stack: 'group_key', label: 'has_label' };

function regexOk(v: string): boolean {
  try { new RegExp(v, 'i'); return true; } catch { return false; }
}

function build(field: string, opIn: unknown, valueIn: unknown, negate: boolean, headerIn: unknown): RuleCond | null {
  let op: string = isIn(OPS, opIn) ? opIn : 'contains';
  let value = VALUELESS.has(op) ? '' : str(valueIn, 200);
  let f = field;
  if (f === 'domain') {
    value = value.replace(/^@+/, '').trim();
    if (!value) return null;
    f = 'from'; op = 'ends_with'; value = `@${value}`;
  } else {
    f = TOKEN_FIELD[f] ?? f;
  }
  if (!isIn(FIELDS, f)) return null;
  if (!VALUELESS.has(op) && !value) return null;
  if (op === 'regex' && !regexOk(value)) return null;
  const c: RuleCond = { field: f, op, value };
  if (f === 'header') {
    const header = str(headerIn, 60);
    if (!/^[A-Za-z0-9-]+$/.test(header)) return null;
    c.header = header;
  }
  if (negate) c.negate = true;
  return c;
}

function cond(raw: unknown): RuleCond | null {
  if (Array.isArray(raw)) {
    let field = str(raw[0], 80);
    let header: string | undefined;
    if (/^header:/i.test(field)) { header = field.slice(7).trim(); field = 'header'; }
    let op = str(raw[1], 30);
    const neg = op.startsWith('!');
    if (neg) op = op.slice(1);
    return build(field, op, raw[2], neg, header);
  }
  const o = obj(raw);
  if (!o || typeof o.field !== 'string') return null;
  return build(o.field, o.op, o.value, o.negate === true, o.header);
}

const key = (s: string): string => s.toLowerCase().replace(/[^a-z0-9]/g, '').replace(/s$/, '');

function label(raw: unknown, labels: string[]): string {
  const l = str(raw, 60);
  if (!l) return '';
  const low = l.toLowerCase();
  const exact = labels.find((x) => x.toLowerCase() === low);
  if (exact) return exact;
  const k = key(l);
  const close = k ? labels.find((x) => key(x) === k) : undefined;
  return close ?? l;
}

function days(v: unknown): number | null {
  const n = typeof v === 'number' ? v : /^\d{1,4}$/.test(String(v).trim()) ? Number(v) : NaN;
  return Number.isInteger(n) && n >= 1 && n <= MAX_DAYS ? n : null;
}

function act(raw: unknown, labels: string[]): RuleAct | null {
  if (typeof raw === 'string') {
    const s = raw.trim();
    const i = s.indexOf(':');
    const head = (i < 0 ? s : s.slice(0, i)).trim().toLowerCase();
    const arg = i < 0 ? '' : s.slice(i + 1).trim();
    switch (head) {
      case 'label': case 'unlabel': {
        const l = label(arg, labels);
        return l ? { type: head === 'label' ? 'add_label' : 'remove_label', label: l } : null;
      }
      case 'archive': return { type: 'archive' };
      case 'read': return { type: 'mark_read' };
      case 'move': return isIn(CONTAINERS, arg.toLowerCase()) ? { type: 'move', container: arg.toLowerCase() } : null;
      case 'needs': return { type: 'set_needs_action', value: true };
      case '!needs': return { type: 'set_needs_action', value: false };
      case 'dev': return { type: 'move_to_dev' };
      case 'delete': {
        if (!arg) return { type: 'delete' };
        const d = days(arg);
        return d ? { type: 'delete_after', days: d } : null;
      }
      default: return null;
    }
  }
  const o = obj(raw);
  if (!o || !isIn(ACTION_TYPES, o.type)) return null;
  switch (o.type) {
    case 'add_label':
    case 'remove_label': {
      const l = label(o.label, labels);
      return l ? { type: o.type, label: l } : null;
    }
    case 'move':
      return isIn(CONTAINERS, o.container) ? { type: 'move', container: o.container } : null;
    case 'set_needs_action':
      return { type: 'set_needs_action', value: o.value !== false };
    case 'delete_after': {
      const d = days(o.days);
      return d ? { type: 'delete_after', days: d } : null;
    }
    default:
      return { type: o.type };
  }
}

/**
 * Model output (compact or old object format) -> editor-ready rule. Drops invalid conditions and
 * actions; null when no condition or no action survives.
 */
export function normalize(raw: unknown, labels: string[] = []): RuleDraft | null {
  const o = obj(raw);
  if (!o) return null;
  const list = (v: unknown): unknown[] => (Array.isArray(v) ? v : []);
  const old = obj(o.conditions);
  const rawConds = o.c ?? (old ? old.conditions : o.conditions);
  const m = o.m ?? o.match ?? old?.match;
  const conditions = list(rawConds).map(cond).filter((c): c is RuleCond => !!c);
  const seen = new Set<string>();
  const actions = list(o.a ?? o.actions).map((a) => act(a, labels)).filter((a): a is RuleAct => {
    if (!a) return false;
    const k = JSON.stringify(a);
    return !seen.has(k) && !!seen.add(k);
  });
  if (!conditions.length || !actions.length) return null;
  return {
    name: str(o.n ?? o.name, 60) || `${conditions[0]!.field} ${conditions[0]!.value}`.trim().slice(0, 60),
    enabled: true,
    conditions: { match: m === 'any' ? 'any' : 'all', conditions },
    actions,
  };
}
