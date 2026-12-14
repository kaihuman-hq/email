// Compose drafts: the form <-> `/drafts/{key}` body, the save schedule, and recipient parsing.

import type { Upload } from '../api/types.ts';

export interface Form {
  to: string[]; cc: string[]; bcc: string[]; subject: string; body: string;
  mode: 'new' | 'reply' | 'reply_all' | 'forward'; from: string; uploads: string[];
  /** Project the sent conversation joins (web field `project`); absent / '' = none. */
  project?: string;
}

/** Server key: `<thread id>` for a reply, `new` for new mail (same keys as the web). */
export const draftKey = (thread?: string, forward = false): string => (thread ? (forward ? `${thread}:fwd` : thread) : 'new');

/** `PUT /drafts/{key}` body (web shape: fields are strings, `atts` = comma-separated upload ids). */
export function toServer(f: Form, at: number, rev?: number): Record<string, unknown> {
  const mode = f.mode === 'new' ? '' : f.mode === 'reply_all' ? 'all' : f.mode === 'forward' ? 'forward' : 'reply';
  const fields: Record<string, unknown> = { to: f.to.join(', '), cc: f.cc.join(', '), bcc: f.bcc.join(', '), subject: f.subject, mode, from: f.from };
  if (f.uploads.length) fields.atts = f.uploads.join(',');
  if (f.project) fields.project = f.project;
  const out: Record<string, unknown> = { body: f.body, fields, updated_at: at };
  if (rev !== undefined) out.rev = rev;
  return out;
}

/**
 * A stored draft back into form fields (missing fields keep `base`). Upload ids: the GET answer's
 * top-level `atts` array (`[{id, name, ...}]`), else the `fields.atts` comma string.
 */
export function fromServer(d: { body?: unknown; fields?: unknown; atts?: unknown } | null, base: Form): Form {
  if (!d) return base;
  const f = (d.fields && typeof d.fields === 'object' ? d.fields : {}) as Record<string, unknown>;
  const str = (v: unknown, dflt: string) => (typeof v === 'string' ? v : dflt);
  const list = (v: unknown, dflt: string[]) => (typeof v === 'string' ? splitAddrs(v) : dflt);
  const atts = Array.isArray(d.atts)
    ? d.atts.map((a) => String((a as { id?: unknown } | null)?.id ?? '')).filter(Boolean)
    : typeof f.atts === 'string' ? f.atts.split(',').map((x) => x.trim()).filter(Boolean) : base.uploads;
  return {
    ...base,
    to: list(f.to, base.to), cc: list(f.cc, base.cc), bcc: list(f.bcc, base.bcc),
    subject: str(f.subject, base.subject), body: str(d.body, base.body), from: str(f.from, base.from) || base.from,
    uploads: atts,
    ...(typeof f.project === 'string' && f.project ? { project: f.project } : {}),
  };
}

/** Photo chips for the form's upload ids (the one truth): known uploads by id, else "Attachment". */
export function chipsOf(ids: string[], known: ReadonlyMap<string, Upload>): Upload[] {
  return ids.map((id) => known.get(id) ?? { id, name: 'Attachment', size: 0, type: '' });
}

/** Nothing worth keeping: no text typed beyond what the form opened with. */
export function isEmpty(f: Form, opened: Form): boolean {
  return f.body.trim() === opened.body.trim() && f.subject === opened.subject && f.uploads.length === 0
    && (f.project ?? '') === (opened.project ?? '')
    && f.to.join() === opened.to.join() && f.cc.join() === opened.cc.join() && f.bcc.length === 0;
}

export const QUIET_MS = 1500;
export const MAX_WAIT_MS = 6000;

/**
 * Debounce with a ceiling: save 1.5 s after the last edit, but never later than 6 s after the first
 * unsaved edit (long typing still reaches the server). Returns the ms epoch of the next save, or null.
 */
export function saveAt(firstDirty: number | null, lastEdit: number | null): number | null {
  if (firstDirty === null || lastEdit === null) return null;
  return Math.min(lastEdit + QUIET_MS, firstDirty + MAX_WAIT_MS);
}

/** Pure scheduler over a clock: `edit(now)` marks dirty, `due(now)` says whether to save, `saved()` clears. */
export function schedule() {
  let first: number | null = null;
  let last: number | null = null;
  return {
    edit(now: number) { if (first === null) first = now; last = now; },
    next: () => saveAt(first, last),
    due(now: number) { const t = saveAt(first, last); return t !== null && now >= t; },
    saved() { first = null; last = null; },
    dirty: () => first !== null,
  };
}

/** "Ana <ana@x.example>, bo@y.example; c@z" -> addresses as typed, trimmed, no empties. */
export function splitAddrs(s: string): string[] {
  const out: string[] = [];
  let cur = '';
  let quoted = false;
  let angle = false;
  for (const ch of s) {
    if (ch === '"') quoted = !quoted;
    if (ch === '<') angle = true;
    if (ch === '>') angle = false;
    if ((ch === ',' || ch === ';' || ch === '\n') && !quoted && !angle) { if (cur.trim()) out.push(cur.trim()); cur = ''; continue; }
    cur += ch;
  }
  if (cur.trim()) out.push(cur.trim());
  return out;
}

/** The bare address of "Name <a@b>" or "a@b". */
export function bareAddr(s: string): string {
  const m = /<([^>]+)>/.exec(s);
  return (m ? m[1]! : s).trim().toLowerCase();
}

/** Plausible address: one @, a dot in the domain, no spaces. */
export const validAddr = (s: string): boolean => /^[^\s@<>]+@[^\s@<>]+\.[^\s@<>]+$/.test(bareAddr(s));

/** "Re: " once (Re/RE/Aw/Fwd kept as is). */
export function replySubject(s: string): string {
  return /^(re|aw|sv|antw)\s*:/i.test(s.trim()) ? s.trim() : `Re: ${s.trim()}`;
}

/** "Fwd: " once (Fwd/Fw kept as is). */
export function forwardSubject(s: string): string {
  return /^(fwd?|wg)\s*:/i.test(s.trim()) ? s.trim() : `Fwd: ${s.trim()}`;
}
