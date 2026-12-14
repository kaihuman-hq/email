// Shape checks for the triage fixtures: the checker for a fixture file name, or null to fall back
// to the built-in ones in check-core.ts.
import { checkThreadDoc } from './check-core.ts';

type Rec = Record<string, unknown>;
const isRec = (v: unknown): v is Rec => typeof v === 'object' && v !== null && !Array.isArray(v);
const int = (v: unknown) => Number.isInteger(v);

export function checkInvite(v: unknown, path = 'invite'): string[] {
  const p: string[] = [];
  if (!isRec(v)) return [`${path}: expected object`];
  if (typeof v.title !== 'string') p.push(`${path}.title: expected string`);
  for (const k of ['start', 'end']) if (!int(v[k])) p.push(`${path}.${k}: expected integer`);
  for (const k of ['all_day', 'cancelled', 'can_answer']) if (typeof v[k] !== 'boolean') p.push(`${path}.${k}: expected boolean`);
  if (v.where !== undefined && typeof v.where !== 'string') p.push(`${path}.where: expected string`);
  if (v.answer !== undefined && !['yes', 'maybe', 'no'].includes(v.answer as string)) p.push(`${path}.answer: expected one of yes|maybe|no`);
  return p;
}

/** ThreadDoc with the v2 fields: `unsub` (required), `invite`, `thread.projects`, state `remind_at` / `delete_on`. */
export function checkThreadDoc2(v: unknown): string[] {
  const p = checkThreadDoc(v);
  if (!isRec(v)) return p;
  if (typeof v.unsub !== 'boolean') p.push('thread_doc.unsub: expected boolean');
  if (v.invite !== undefined) p.push(...checkInvite(v.invite, 'thread_doc.invite'));
  const t = isRec(v.thread) ? v.thread : {};
  if (t.projects !== undefined && !(Array.isArray(t.projects) && t.projects.length && t.projects.every((x) => typeof x === 'string'))) {
    p.push('thread_doc.thread.projects: expected non-empty string array or absent');
  }
  const s = isRec(t.state) ? t.state : {};
  if (s.remind_at !== undefined && !int(s.remind_at)) p.push('thread_doc.thread.state.remind_at: expected integer');
  if (s.delete_on !== undefined && !/^\d{4}-\d{2}-\d{2}$/.test(String(s.delete_on))) p.push('thread_doc.thread.state.delete_on: expected YYYY-MM-DD');
  return p;
}

export function checkConfig(v: unknown): string[] {
  const p: string[] = [];
  if (!isRec(v)) return ['config: expected object'];
  if (v.kaihuman_url !== undefined && typeof v.kaihuman_url !== 'string') p.push('config.kaihuman_url: expected string');
  if (typeof v.calendar !== 'boolean') p.push('config.calendar: expected boolean');
  if (!['important', 'all'].includes(v.notify_scope as string)) p.push('config.notify_scope: expected one of important|all');
  if (!Array.isArray(v.categories)) p.push('config.categories: expected array');
  else v.categories.forEach((c, i) => {
    if (!isRec(c) || typeof c.id !== 'string' || typeof c.label !== 'string') p.push(`config.categories[${i}]: expected {id,label}`);
  });
  if (!Array.isArray(v.delete_after_days) || !v.delete_after_days.every(int)) p.push('config.delete_after_days: expected integer array');
  if (!Array.isArray(v.labels)) p.push('config.labels: expected array');
  else v.labels.forEach((l, i) => {
    if (!isRec(l) || typeof l.name !== 'string' || !int(l.hue) || !int(l.n) || !int(l.unread)) p.push(`config.labels[${i}]: expected {name,hue,n,unread}`);
  });
  return p;
}

export function triageChecker(file: string): ((v: unknown) => string[]) | null {
  if (file === 'config.json') return checkConfig;
  if (file === 'thread-invite.json') return checkThreadDoc2;
  return null;
}
