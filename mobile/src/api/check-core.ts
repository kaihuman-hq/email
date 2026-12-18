// Runtime checkers for the /api/v1 shapes (see types.ts). Each returns a list of problems
// with JSON paths; an empty list means the value is fine.

import { triageChecker } from './check-triage-core.ts';
import { zeroChecker } from './check-zero-core.ts';
import { manageChecker } from './check-manage-core.ts';

type Rec = Record<string, unknown>;
type P = string[];

const VIEWS = ['screener', 'needs-answer', 'waiting', 'feed', 'paper-trail', 'done', 'todos', 'set-aside', 'snoozed'];
const CONTAINERS = ['screener', 'needs-answer', 'waiting', 'feed', 'paper-trail', 'done'];
const RINGS = ['hi', 'mid', 'lo', 'me'];
const SECTIONS = ['needs-you', 'todo', 'due', 'stale', 'problems'];

function isRec(v: unknown): v is Rec {
  return typeof v === 'object' && v !== null && !Array.isArray(v);
}

function obj(v: unknown, path: string, p: P): Rec | null {
  if (!isRec(v)) {
    p.push(`${path}: expected object`);
    return null;
  }
  return v;
}

function str(o: Rec, k: string, path: string, p: P): void {
  if (typeof o[k] !== 'string') p.push(`${path}.${k}: expected string`);
}
function optStr(o: Rec, k: string, path: string, p: P): void {
  if (o[k] !== undefined && typeof o[k] !== 'string') p.push(`${path}.${k}: expected string`);
}
function bool(o: Rec, k: string, path: string, p: P): void {
  if (typeof o[k] !== 'boolean') p.push(`${path}.${k}: expected boolean`);
}
function int(o: Rec, k: string, path: string, p: P): void {
  if (!Number.isInteger(o[k])) p.push(`${path}.${k}: expected integer`);
}
function optInt(o: Rec, k: string, path: string, p: P): void {
  if (o[k] !== undefined && !Number.isInteger(o[k])) p.push(`${path}.${k}: expected integer`);
}
function num(o: Rec, k: string, path: string, p: P): void {
  if (typeof o[k] !== 'number' || !Number.isFinite(o[k])) p.push(`${path}.${k}: expected number`);
}
function oneOf(v: unknown, set: string[], path: string, p: P): void {
  if (typeof v !== 'string' || !set.includes(v)) p.push(`${path}: expected one of ${set.join('|')}`);
}
function idStr(v: unknown, path: string, p: P): void {
  if (typeof v !== 'string' || !/^[0-9]+$/.test(v)) p.push(`${path}: expected decimal string id`);
}
function arr(o: Rec, k: string, path: string, p: P): unknown[] | null {
  if (!Array.isArray(o[k])) {
    p.push(`${path}.${k}: expected array`);
    return null;
  }
  return o[k] as unknown[];
}
function strArr(o: Rec, k: string, path: string, p: P): void {
  const a = arr(o, k, path, p);
  a?.forEach((x, i) => {
    if (typeof x !== 'string') p.push(`${path}.${k}[${i}]: expected string`);
  });
}

function tile(v: unknown, path: string, p: P): void {
  const o = obj(v, path, p);
  if (!o) return;
  str(o, 'text', path, p);
  if (o.hue !== undefined) num(o, 'hue', path, p);
  optStr(o, 'svc', path, p);
  oneOf(o.ring, RINGS, `${path}.ring`, p);
}

function who(v: unknown, path: string, p: P): void {
  const o = obj(v, path, p);
  if (!o) return;
  str(o, 'name', path, p);
  str(o, 'addr', path, p);
  bool(o, 'mine', path, p);
  if (o.tile !== undefined) tile(o.tile, `${path}.tile`, p);
}

function thread(v: unknown, path: string, p: P): void {
  const o = obj(v, path, p);
  if (!o) return;
  if (o.t !== 'thread') p.push(`${path}.t: expected "thread"`);
  idStr(o.id, `${path}.id`, p);
  str(o, 'subject', path, p);
  str(o, 'snippet', path, p);
  int(o, 'at', path, p);
  bool(o, 'unread', path, p);
  int(o, 'n', path, p);
  oneOf(o.container, CONTAINERS, `${path}.container`, p);
  who(o.from, `${path}.from`, p);
  bool(o, 'att', path, p);
  bool(o, 'needs', path, p);
  strArr(o, 'labels', path, p);
  const s = obj(o.state, `${path}.state`, p);
  if (s) {
    bool(s, 'todo', `${path}.state`, p);
    bool(s, 'aside', `${path}.state`, p);
    optInt(s, 'snoozed_until', `${path}.state`, p);
    bool(s, 'muted', `${path}.state`, p);
  }
  if (o.stack !== undefined) {
    const st = obj(o.stack, `${path}.stack`, p);
    if (st) {
      str(st, 'key', `${path}.stack`, p);
      str(st, 'title', `${path}.stack`, p);
    }
  }
  optStr(o, 'excerpt', path, p);
  if (o.to !== undefined) {
    if (!Array.isArray(o.to) || !o.to.length) p.push(`${path}.to: expected non-empty array or absent`);
    else o.to.forEach((w, i) => who(w, `${path}.to[${i}]`, p));
  }
  if (o.dev !== undefined) dev(o.dev, `${path}.dev`, p);
  if (o.invite !== undefined) rowInvite(o.invite, `${path}.invite`, p);
  optStr(o, 'category', path, p);
  optStr(o, 'warn', path, p);
}

const DEV_SOURCES = ['github', 'npm', 'crates'];
const DEV_KINDS = ['pr', 'issue', 'ci', 'release', 'security', 'package', 'account', 'other'];
const DEV_STATUS = ['open', 'merged', 'closed', 'failed', 'passed', 'info'];

function dev(v: unknown, path: string, p: P): void {
  const o = obj(v, path, p);
  if (!o) return;
  oneOf(o.source, DEV_SOURCES, `${path}.source`, p);
  oneOf(o.kind, DEV_KINDS, `${path}.kind`, p);
  oneOf(o.status, DEV_STATUS, `${path}.status`, p);
  str(o, 'title', path, p);
  for (const k of ['repo', 'ref', 'needs', 'status_label']) optStr(o, k, path, p);
}

function rowInvite(v: unknown, path: string, p: P): void {
  const o = obj(v, path, p);
  if (!o) return;
  oneOf(o.kind, ['invite', 'update', 'cancelled', 'reply'], `${path}.kind`, p);
  optStr(o, 'when', path, p);
  if (o.answer !== undefined) oneOf(o.answer, ['yes', 'maybe', 'no'], `${path}.answer`, p);
}

function stack(v: unknown, path: string, p: P): void {
  const o = obj(v, path, p);
  if (!o) return;
  if (o.t !== 'stack') p.push(`${path}.t: expected "stack"`);
  str(o, 'key', path, p);
  str(o, 'title', path, p);
  str(o, 'kind', path, p);
  int(o, 'n', path, p);
  int(o, 'unread', path, p);
  int(o, 'at', path, p);
  thread(o.newest, `${path}.newest`, p);
}

function item(v: unknown, path: string, p: P): void {
  if (isRec(v) && v.t === 'stack') stack(v, path, p);
  else if (isRec(v) && v.t === 'thread') thread(v, path, p);
  else p.push(`${path}.t: expected "thread" or "stack"`);
}

function items(o: Rec, k: string, path: string, p: P): void {
  arr(o, k, path, p)?.forEach((x, i) => item(x, `${path}.${k}[${i}]`, p));
}

function counts(v: unknown, path: string, p: P): void {
  const o = obj(v, path, p);
  if (!o) return;
  for (const view of VIEWS) {
    const c = obj(o[view], `${path}.${view}`, p);
    if (c) {
      int(c, 'total', `${path}.${view}`, p);
      int(c, 'unread', `${path}.${view}`, p);
    }
  }
  for (const k of Object.keys(o)) if (!VIEWS.includes(k)) p.push(`${path}.${k}: unknown view key`);
}

export function checkHome(v: unknown): string[] {
  const p: P = [];
  const o = obj(v, 'home', p);
  if (!o) return p;
  for (const k of ['open', 'needs_you', 'handled_today']) int(o, k, 'home', p);
  counts(o.counts, 'home.counts', p);
  const z = obj(o.zero, 'home.zero', p);
  if (z) {
    int(z, 'streak', 'home.zero', p);
    int(z, 'best', 'home.zero', p);
    bool(z, 'done_today', 'home.zero', p);
  }
  const sy = obj(o.sync, 'home.sync', p);
  if (sy) {
    bool(sy, 'backfill_done', 'home.sync', p);
    int(sy, 'stored', 'home.sync', p);
    int(sy, 'last_at', 'home.sync', p);
  }
  const sc = obj(o.screener, 'home.screener', p);
  if (sc) {
    int(sc, 'senders', 'home.screener', p);
    const t = arr(sc, 'tiles', 'home.screener', p);
    if (t && t.length > 5) p.push('home.screener.tiles: at most 5');
    t?.forEach((x, i) => tile(x, `home.screener.tiles[${i}]`, p));
  }
  arr(o, 'agenda', 'home', p)?.forEach((x, i) => {
    const path = `home.agenda[${i}]`;
    const e = obj(x, path, p);
    if (!e) return;
    int(e, 'start', path, p);
    int(e, 'end', path, p);
    bool(e, 'all_day', path, p);
    str(e, 'title', path, p);
    optStr(e, 'where', path, p);
  });
  arr(o, 'sections', 'home', p)?.forEach((x, i) => {
    const path = `home.sections[${i}]`;
    const s = obj(x, path, p);
    if (!s) return;
    oneOf(s.key, SECTIONS, `${path}.key`, p);
    str(s, 'title', path, p);
    int(s, 'total', path, p);
    if (Array.isArray(s.items) && s.items.length > 4) p.push(`${path}.items: at most 4`);
    items(s, 'items', path, p);
    if (s.notes !== undefined) {
      const n = obj(s.notes, `${path}.notes`, p);
      if (n)
        for (const [id, text] of Object.entries(n)) {
          idStr(id, `${path}.notes.${id}`, p);
          if (typeof text !== 'string') p.push(`${path}.notes.${id}: expected string`);
        }
    }
  });
  optInt(o, 'next_wake', 'home', p);
  return p;
}

export function checkListPage(v: unknown): string[] {
  const p: P = [];
  const o = obj(v, 'list', p);
  if (!o) return p;
  items(o, 'items', 'list', p);
  if (o.next !== null && typeof o.next !== 'string') p.push('list.next: expected string or null');
  str(o, 'asof', 'list', p);
  int(o, 'total', 'list', p);
  return p;
}

export function checkScreener(v: unknown): string[] {
  const p: P = [];
  const o = obj(v, 'screener', p);
  if (!o) return p;
  arr(o, 'senders', 'screener', p)?.forEach((x, i) => {
    const path = `screener.senders[${i}]`;
    const s = obj(x, path, p);
    if (!s) return;
    str(s, 'addr', path, p);
    str(s, 'name', path, p);
    str(s, 'domain', path, p);
    int(s, 'n', path, p);
    strArr(s, 'subjects', path, p);
    optStr(s, 'category', path, p);
    optStr(s, 'warn', path, p);
    tile(s.tile, `${path}.tile`, p);
    arr(s, 'thread_ids', path, p)?.forEach((id, j) => idStr(id, `${path}.thread_ids[${j}]`, p));
  });
  return p;
}

export function checkThreadDoc(v: unknown): string[] {
  const p: P = [];
  const o = obj(v, 'doc', p);
  if (!o) return p;
  thread(o.thread, 'doc.thread', p);
  const ms = arr(o, 'messages', 'doc', p);
  let last = -Infinity;
  ms?.forEach((x, i) => {
    const path = `doc.messages[${i}]`;
    const m = obj(x, path, p);
    if (!m) return;
    idStr(m.id, `${path}.id`, p);
    who(m.from, `${path}.from`, p);
    strArr(m, 'to', path, p);
    strArr(m, 'cc', path, p);
    int(m, 'at', path, p);
    if (typeof m.at === 'number') {
      if (m.at < last) p.push(`${path}.at: messages must be oldest first`);
      last = m.at;
    }
    bool(m, 'read', path, p);
    str(m, 'text', path, p);
    bool(m, 'has_html', path, p);
    bool(m, 'show_html', path, p);
    bool(m, 'blocked_images', path, p);
    strArr(m, 'trackers', path, p);
    arr(m, 'attachments', path, p)?.forEach((a, j) => {
      const ap = `${path}.attachments[${j}]`;
      const at = obj(a, ap, p);
      if (!at) return;
      int(at, 'n', ap, p);
      str(at, 'name', ap, p);
      str(at, 'type', ap, p);
      optInt(at, 'size', ap, p);
    });
  });
  const r = obj(o.reply, 'doc.reply', p);
  if (r) {
    str(r, 'from', 'doc.reply', p);
    strArr(r, 'to', 'doc.reply', p);
    strArr(r, 'cc', 'doc.reply', p);
    str(r, 'subject', 'doc.reply', p);
  }
  return p;
}

export function checkSearch(v: unknown): string[] {
  const p: P = [];
  const o = obj(v, 'search', p);
  if (!o) return p;
  arr(o, 'items', 'search', p)?.forEach((x, i) => thread(x, `search.items[${i}]`, p));
  if (o.next !== null && typeof o.next !== 'string') p.push('search.next: expected string or null');
  optStr(o, 'did_you_mean', 'search', p);
  optStr(o, 'notice', 'search', p);
  return p;
}

export function checkIdentities(v: unknown): string[] {
  const p: P = [];
  const o = obj(v, 'identities', p);
  if (!o) return p;
  arr(o, 'identities', 'identities', p)?.forEach((x, i) => {
    const path = `identities.identities[${i}]`;
    const e = obj(x, path, p);
    if (!e) return;
    str(e, 'addr', path, p);
    str(e, 'name', path, p);
    str(e, 'via', path, p);
    bool(e, 'default', path, p);
    optStr(e, 'signature', path, p);
  });
  return p;
}

/** Checker for a fixture file: triage / manage checkers first (WP-M3 / WP-M4), then the v1 ones. */
export function checkerFor(file: string): (v: unknown) => string[] {
  const own = triageChecker(file) ?? manageChecker(file) ?? zeroChecker(file);
  if (own) return own;
  if (file === 'home.json') return checkHome;
  if (file.startsWith('list-')) return checkListPage;
  if (file === 'screener.json') return checkScreener;
  if (file.startsWith('thread-')) return checkThreadDoc;
  if (file === 'search.json') return checkSearch;
  if (file === 'identities.json') return checkIdentities;
  throw new Error(`no checker for fixture ${file}`);
}
