// Draft autosave (v15): pure helpers, tested in draft-core.test.ts.

/** Fields of one compose / reply form; `mode` is the reply mode radio ('' for new mail). */
export interface Draft { to: string; cc: string; bcc: string; subject: string; body: string; mode: string; at: number }

/** Drafts older than this (ms) are not offered again. */
export const MAX_AGE = 30 * 24 * 3600 * 1000;

/** localStorage key: one draft per new message and one per thread. */
export const draftKey = (thread: string, resend = ''): string =>
  resend ? `draft:resend:${resend}` : `draft:${thread || 'new'}`;

/** Worth keeping: a subject or body that differs from what the form opened with ("Re: …", signature). */
export const worthSaving = (d: Draft, init: { body: string; subject: string }): boolean =>
  (d.subject.trim() !== '' && d.subject.trim() !== init.subject.trim())
  || (d.body.trim() !== '' && d.body.trim() !== init.body.trim());

export const fresh = (d: Draft | null, now: number): d is Draft => !!d && now - d.at <= MAX_AGE;
