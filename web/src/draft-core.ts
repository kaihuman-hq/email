// Draft autosave (v15): pure helpers, tested in draft-core.test.ts.
import type { Att } from './attach-core';

/** Fields of one compose / reply form; `mode` is the reply mode radio ('' for new mail). */
export interface Draft {
  to: string; cc: string; bcc: string; subject: string; body: string; mode: string; at: number;
  /** v22: `at` of the copy the server last accepted (absent = never synced). */
  sv?: number;
  /** fix WP-2: server revision this copy is based on (absent = never synced). */
  rev?: number;
  /** fix WP-2: uploaded files (pending uploads held by the server draft). */
  atts?: Att[];
  /** fix WP-2: sending address (`select[name=from]`). */
  from?: string;
  /** "Send separately" ticked (new mail only). */
  separate?: boolean;
  /** Projects: project chosen in the compose form (`select[name=project]`, name; absent = none). */
  project?: string;
}

/** Mode the form shows when a draft comes back: an explicit Reply all / Forward (`a`, `Shift F`)
 * wins; a plain reply (or new mail) takes the draft's mode. */
export const draftMode = (opened: string, saved: string): string =>
  opened && opened !== 'reply' ? opened : (saved || opened);

/** Drafts older than this (ms) are not offered again. */
export const MAX_AGE = 30 * 24 * 3600 * 1000;

/** localStorage key: one draft per new message and one per thread. */
export const draftKey = (thread: string, resend = '', named = ''): string =>
  resend ? `draft:resend:${resend}` : /^agent:[\w-]+:\d+$/.test(named) ? `draft:${named}` : thread ? `draft:${thread}` : /^new:\d+$/.test(named) ? `draft:${named}` : 'draft:new';

/** Worth keeping: a subject or body that differs from what the form opened with ("Re: …", signature). */
export const worthSaving = (d: Draft, init: { body: string; subject: string }): boolean =>
  (d.atts?.length ?? 0) > 0
  || (d.subject.trim() !== '' && d.subject.trim() !== init.subject.trim())
  || (d.body.trim() !== '' && d.body.trim() !== init.body.trim());

export const fresh = (d: Draft | null, now: number): d is Draft => !!d && now - d.at <= MAX_AGE;

// v22 WP-C: drafts on the server. localStorage stays the first write; the server copy follows.

/** Draft as `GET /drafts/{key}` returns it (`updated_at` = the writer's clock, ms). */
export interface ServerDraft {
  body: string;
  fields: Partial<Record<'to' | 'cc' | 'bcc' | 'subject' | 'mode' | 'from' | 'atts' | 'separate' | 'project', string>> | null;
  updated_at: number;
  /** fix WP-2: on GET the stored revision, on PUT the revision the edit is based on. */
  rev?: number;
  /** fix WP-2 (GET only): files the draft still holds. */
  atts?: Att[];
}

/** Server key: the localStorage key without `draft:`. */
export const serverKey = (localKey: string): string => localKey.replace(/^draft:/, '');

export const toServer = (d: Draft): ServerDraft => {
  const fields: NonNullable<ServerDraft['fields']> = { to: d.to, cc: d.cc, bcc: d.bcc, subject: d.subject, mode: d.mode };
  if (d.from !== undefined) fields.from = d.from;
  if (d.separate) fields.separate = '1';
  if (d.project) fields.project = d.project;
  if (d.atts) fields.atts = d.atts.map((a) => a.id).join(',');
  return { body: d.body, fields, updated_at: d.at, ...(d.rev !== undefined ? { rev: d.rev } : {}) };
};

export const fromServer = (s: ServerDraft): Draft => {
  const f = s.fields ?? {};
  const d: Draft = { to: f.to ?? '', cc: f.cc ?? '', bcc: f.bcc ?? '', subject: f.subject ?? '', body: s.body, mode: f.mode ?? '', at: s.updated_at, sv: s.updated_at };
  if (s.rev !== undefined) d.rev = s.rev;
  if (s.atts) d.atts = s.atts;
  if (f.from !== undefined) d.from = f.from;
  if (f.separate === '1') d.separate = true;
  if (f.project) d.project = f.project;
  return d;
};

/** What to do once the server answered on open.
 * `server` null = 404. `typed` = the user changed the form since it opened.
 * - take: the server copy is newer (another device) and nothing was typed here: show it.
 * - drop: the local copy was on the server once and is gone there (sent or discarded elsewhere).
 * - push: the local copy is newer or never reached the server (offline): send it.
 * - keep: nothing to do (equal, or the user is already typing: their next save wins). */
export type Sync = 'take' | 'drop' | 'push' | 'keep' | 'conflict';
/** fix WP-2: with revisions on both sides the clocks are not compared. A newer server rev is
 * taken when nothing here is unsynced (and nothing was typed), else it is a `conflict` (the user
 * chooses: "Use theirs / Keep mine"), unless both copies hold the same text. */
export function reconcile(local: Draft | null, server: ServerDraft | null, typed: boolean): Sync {
  if (server && local && server.rev !== undefined && local.rev !== undefined) {
    const unsynced = !(local.sv && local.at <= local.sv);
    if (server.rev === local.rev) return unsynced ? 'push' : 'keep';
    if (server.body === local.body) return 'take';
    return unsynced || typed ? 'conflict' : 'take';
  }
  if (!server) {
    if (!local) return 'keep';
    if (local.sv && local.at <= local.sv) return typed ? 'keep' : 'drop';
    return 'push';
  }
  if (!local || server.updated_at > local.at) return typed ? 'keep' : 'take';
  return server.updated_at < local.at ? 'push' : 'keep';
}

/** Trailing debounce with an explicit flush (used for the 2 s server write and `pagehide`). */
export function debounce(fn: () => void, ms: number): { call: () => void; flush: () => void; cancel: () => void } {
  let t: ReturnType<typeof setTimeout> | undefined;
  const cancel = () => { if (t !== undefined) clearTimeout(t); t = undefined; };
  return {
    call: () => { cancel(); t = setTimeout(() => { t = undefined; fn(); }, ms); },
    flush: () => { if (t !== undefined) { cancel(); fn(); } },
    cancel,
  };
}

/** Same content (clocks and revisions aside): an event that changed nothing (a blur `change`
 * when the form is moved, fix WP-2) must not make a new local copy that looks unsynced. */
export const sameDraft = (a: Draft, b: Draft): boolean =>
  a.to === b.to && a.cc === b.cc && a.bcc === b.bcc && a.subject === b.subject && a.body === b.body
  && a.mode === b.mode && (a.from ?? '') === (b.from ?? '') && (a.project ?? '') === (b.project ?? '') && !!a.separate === !!b.separate
  && (a.atts ?? []).map((x) => x.id).join(',') === (b.atts ?? []).map((x) => x.id).join(',');
