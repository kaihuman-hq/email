// Shape checks for the manage fixtures: the checker for a fixture file name,
// or null to fall back to the built-in ones in check-core.ts.
type Rec = Record<string, unknown>;
type P = string[];
type Check = (v: unknown, path: string, p: P) => void;

const isRec = (v: unknown): v is Rec => typeof v === 'object' && v !== null && !Array.isArray(v);
const isInt = (v: unknown) => Number.isInteger(v);
const isId = (v: unknown) => typeof v === 'string' && /^[0-9]+$/.test(v);
const FIELDS = ['from', 'to', 'subject', 'list_id', 'header', 'group_key', 'has_label'];
const OPS = ['contains', 'equals', 'regex', 'starts_with', 'ends_with', 'not_contains', 'is_empty', 'not_empty'];
const CONTAINERS = ['screener', 'needs-answer', 'waiting', 'feed', 'paper-trail', 'done'];
const ACTS = ['add_label', 'remove_label', 'archive', 'mark_read', 'move_to_dev', 'delete', 'move', 'set_needs_action', 'delete_after'];

const t = (name: string, ok: (v: unknown) => boolean): Check => (v, path, p) => { if (!ok(v)) p.push(`${path}: expected ${name}`); };
const str = t('string', (v) => typeof v === 'string');
const int = t('integer', isInt);
const bool = t('boolean', (v) => typeof v === 'boolean');
const id = t('decimal string id', isId);
/** Outbox rows (UUIDs) and calendar events (Google ids) are opaque strings. */
const key = t('non-empty string', (v) => typeof v === 'string' && v.length > 0);
const opt = (c: Check): Check => (v, path, p) => { if (v !== undefined) c(v, path, p); };
const oneOf = (set: string[]): Check => t(set.join('|'), (v) => typeof v === 'string' && set.includes(v));
const arrOf = (c: Check): Check => (v, path, p) => {
  if (!Array.isArray(v)) { p.push(`${path}: expected array`); return; }
  v.forEach((x, i) => c(x, `${path}[${i}]`, p));
};
const shape = (fields: Record<string, Check>): Check => (v, path, p) => {
  if (!isRec(v)) { p.push(`${path}: expected object`); return; }
  for (const [k, c] of Object.entries(fields)) c(v[k], `${path}.${k}`, p);
};
const nullable = (c: Check): Check => (v, path, p) => { if (v !== null) c(v, path, p); };
const pair: Check = (v, path, p) => {
  if (!Array.isArray(v) || v.length !== 2 || !isInt(v[0]) || !isInt(v[1])) p.push(`${path}: expected [int, int]`);
};

const report = shape({
  received: int, sent: int, rules: int, archived: int, deleted: int, spam: int, senders: int,
  busiest: opt(shape({ hour: int, n: int })), top: arrOf(shape({ addr: str, name: str, n: int })),
  others: opt(shape({ n: int, senders: int })), compare: opt(str),
});
const activity = shape({
  heat: (v, path, p) => {
    shape({ first_day: t('YYYY-MM-DD', (x) => typeof x === 'string' && /^\d{4}-\d\d-\d\d$/.test(x)), days: arrOf(int), levels: arrOf(t('level 0..4', (x) => isInt(x) && (x as number) >= 0 && (x as number) <= 4)) })(v, path, p);
    if (isRec(v) && Array.isArray(v.days) && Array.isArray(v.levels) && v.days.length !== v.levels.length) p.push(`${path}: days and levels differ in length`);
  },
  report: shape({ yesterday: report, week: report }),
  arrivals: arrOf(pair),
  rules: arrOf(shape({ rule_id: id, name: str, total: int, last_at: int, actions: arrOf(str),
    runs: arrOf(shape({ at: int, thread: id, from: str, subject: str, actions: arrOf(str) })) })),
});
const project = shape({ name: str, threads: int, unread_threads: int, last_at: opt(int), contacts: int, hue: int, editable: bool });
const contact = shape({ addr: str, name: str, sent: int, recv: int, last_at: int, mine: bool });
const cond = shape({ field: oneOf(FIELDS), op: oneOf(OPS), value: str, header: opt(str), negate: opt(bool) });
const act: Check = (v, path, p) => {
  shape({ type: oneOf(ACTS) })(v, path, p);
  if (!isRec(v)) return;
  if (v.type === 'add_label' || v.type === 'remove_label') str(v.label, `${path}.label`, p);
  if (v.type === 'move') oneOf(CONTAINERS)(v.container, `${path}.container`, p);
  if (v.type === 'set_needs_action') bool(v.value, `${path}.value`, p);
  if (v.type === 'delete_after') int(v.days, `${path}.days`, p);
};
const rule = shape({ id, name: str, enabled: bool, position: int,
  conditions: shape({ match: oneOf(['all', 'any']), conditions: arrOf(cond) }), actions: arrOf(act) });
const senderRule = shape({ addr: str, decision: oneOf(['allow', 'block']), target: opt(str), n: int });
const outbox = shape({
  scheduled: arrOf(shape({ id: key, to: arrOf(str), subject: str, send_at: int })),
  failed: arrOf(shape({ id: key, to: arrOf(str), subject: str, error: str, at: int })),
  unfiled: arrOf(shape({ id: key, subject: str, error: opt(str) })),
});
const agenda = shape({ connected: bool, items: arrOf(shape({ id: key, start: int, end: int, all_day: bool, title: str, where: opt(str), answer: opt(str) })) });
const signature = shape({ addr: str, markdown: str, new_mail: bool, replies: bool });

const CHECKS: Record<string, Check> = {
  'activity.json': activity,
  'projects.json': shape({ items: arrOf(project) }),
  'project-contacts.json': (v, path, p) => {
    if (!isRec(v)) { p.push(`${path}: expected object`); return; }
    for (const [k, x] of Object.entries(v)) arrOf(contact)(x, `${path}.${k}`, p);
  },
  'rules.json': shape({ smart: arrOf(rule), sender_total: int }),
  'sender-rules.json': shape({ items: arrOf(senderRule), next: nullable(str) }),
  'outbox.json': outbox,
  'agenda.json': agenda,
  'signatures.json': shape({ items: arrOf(signature) }),
};

export function manageChecker(file: string): ((v: unknown) => string[]) | null {
  const c = CHECKS[file];
  if (!c) return null;
  const name = file.replace(/\.json$/, '');
  return (v) => { const p: P = []; c(v, name, p); return p; };
}
