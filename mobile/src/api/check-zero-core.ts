// Shape checks for the inbox-zero routes (`GET /sweep`, `GET /suggestions`, `suggest` on action
// results): the checker for a fixture file name, or null.
type Rec = Record<string, unknown>;
const isRec = (v: unknown): v is Rec => typeof v === 'object' && v !== null && !Array.isArray(v);
const int = (v: unknown) => Number.isInteger(v);
const str = (v: unknown) => typeof v === 'string';
const id = (v: unknown) => str(v) || int(v);

const ACTIONS = ['done', 'delete', 'delete_after', 'move', 'unsub_delete', 'snooze', 'keep'];
const SOURCES = ['expired', 'superseded', 'proposed', 'notice', 'feed', 'todo', 'rest'];
const S_ACTIONS = ['delete', 'delete_after', 'archive', 'move'];

function choice(v: unknown, path: string): string[] {
  if (!isRec(v)) return [`${path}: expected object`];
  const p: string[] = [];
  if (!ACTIONS.includes(v.action as string)) p.push(`${path}.action: expected one of ${ACTIONS.join('|')}`);
  if (v.days !== undefined && !int(v.days)) p.push(`${path}.days: expected integer`);
  if (v.to !== undefined && !str(v.to)) p.push(`${path}.to: expected string`);
  if (v.action === 'delete_after' && !int(v.days)) p.push(`${path}.days: delete_after needs days`);
  if (v.action === 'move' && !str(v.to)) p.push(`${path}.to: move needs to`);
  return p;
}

export function checkBatch(v: unknown, path = 'batch'): string[] {
  if (!isRec(v)) return [`${path}: expected object`];
  const p: string[] = [];
  for (const k of ['id', 'title', 'why']) if (!str(v[k])) p.push(`${path}.${k}: expected string`);
  if (!SOURCES.includes(v.source as string)) p.push(`${path}.source: expected one of ${SOURCES.join('|')}`);
  for (const k of ['count', 'unread']) if (!int(v[k])) p.push(`${path}.${k}: expected integer`);
  if (!Array.isArray(v.ids) || !v.ids.length || !v.ids.every(id)) p.push(`${path}.ids: expected non-empty id array`);
  if (!Array.isArray(v.sample)) p.push(`${path}.sample: expected array`);
  else v.sample.forEach((s, i) => {
    if (!isRec(s) || !id(s.id) || !str(s.subject) || !int(s.at)) p.push(`${path}.sample[${i}]: expected {id, subject, at}`);
  });
  if (v.avatar !== undefined && (!isRec(v.avatar) || !str(v.avatar.addr) || !str(v.avatar.name))) p.push(`${path}.avatar: expected {addr, name} or absent`);
  p.push(...choice(v.suggest, `${path}.suggest`));
  if (!Array.isArray(v.alts)) p.push(`${path}.alts: expected array`);
  else v.alts.forEach((a, i) => p.push(...choice(a, `${path}.alts[${i}]`)));
  if (v.rule !== undefined) {
    const r = v.rule;
    if (!isRec(r) || !str(r.key) || !str(r.text) || !isRec(r.action)) p.push(`${path}.rule: expected {key, text, action}`);
  }
  return p;
}

export function checkSweep(v: unknown): string[] {
  if (!isRec(v)) return ['sweep: expected object'];
  const p: string[] = [];
  if (!Array.isArray(v.batches)) p.push('sweep.batches: expected array');
  else v.batches.forEach((b, i) => p.push(...checkBatch(b, `sweep.batches[${i}]`)));
  if (!isRec(v.setup) || typeof v.setup.notice_rules !== 'boolean' || typeof v.setup.feed_expire !== 'boolean') {
    p.push('sweep.setup: expected {notice_rules: boolean, feed_expire: boolean}');
  }
  for (const k of ['total', 'est_seconds']) if (!int(v[k])) p.push(`sweep.${k}: expected integer`);
  return p;
}

export function checkSuggestNow(v: unknown, path = 'suggest'): string[] {
  if (!isRec(v)) return [`${path}: expected object`];
  const p: string[] = [];
  if (!str(v.key)) p.push(`${path}.key: expected string`);
  if (!str(v.text)) p.push(`${path}.text: expected string`);
  if (!Array.isArray(v.actions) || !v.actions.length) p.push(`${path}.actions: expected non-empty array`);
  else v.actions.forEach((a, i) => {
    if (!isRec(a) || !S_ACTIONS.includes(a.id as string)) p.push(`${path}.actions[${i}].id: expected one of ${S_ACTIONS.join('|')}`);
  });
  return p;
}

export function checkSuggestions(v: unknown): string[] {
  if (!isRec(v) || !Array.isArray(v.items)) return ['suggestions.items: expected array'];
  const p: string[] = [];
  v.items.forEach((s, i) => {
    p.push(...checkSuggestNow(s, `suggestions.items[${i}]`));
    const e = isRec(s) ? s.evidence : undefined;
    if (!isRec(e) || !int(e.n) || !int(e.unopened) || !int(e.days)) p.push(`suggestions.items[${i}].evidence: expected {n, unopened, days}`);
  });
  return p;
}

export function zeroChecker(file: string): ((v: unknown) => string[]) | null {
  if (file === 'sweep.json') return checkSweep;
  if (file === 'suggestions.json') return checkSuggestions;
  return null;
}
