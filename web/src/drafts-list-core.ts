// fix3: Drafts list (palette) and Gmail draft events. Pure helpers, tested in drafts-list-core.test.ts.

/** One row of `GET /drafts`. */
export interface DraftRow { key: string; subject: string; to: string; updated_at: number; origin: 'local' | 'gmail' }

/** Only new-message drafts are opened from the list (`new`, `new:<gm_msgid>`). */
export const isNewKey = (k: string): boolean => k === 'new' || /^new:\d+$/.test(k);

/** Palette row text: subject (or "No subject"), recipient and origin as a hint. */
export function rowLabel(d: DraftRow): { label: string; desc: string } {
  const to = d.to.trim();
  return { label: d.subject.trim() || '(no subject)', desc: `${to ? `to ${to}` : 'no recipient'}${d.origin === 'gmail' ? ' · from Gmail' : ''}` };
}

/** New-message drafts of a `GET /drafts` answer, order kept (newest first). */
export const newDrafts = (rows: unknown): DraftRow[] =>
  Array.isArray(rows) ? (rows as DraftRow[]).filter((d) => d && typeof d.key === 'string' && isNewKey(d.key)) : [];

/** URL that opens the composer bound to a draft key. */
export const draftUrl = (key: string): string =>
  key.startsWith('new:') && isNewKey(key) ? `/compose?draft=${encodeURIComponent(key)}` : '/compose';

export interface DraftEvent { key: string; kind: 'imported' | 'dropped' }

/** What an open composer does with a `draft-changed` event for its key.
 * - apply: imported and nothing unsaved here: take Gmail's text (with a note).
 * - ask-imported: imported while local edits are unsaved: bar "Use Gmail's / Keep mine".
 * - ask-dropped: sent or deleted in Gmail: bar "Discard / Keep". */
export type Reaction = 'apply' | 'ask-imported' | 'ask-dropped';
export const react = (kind: DraftEvent['kind'], unsaved: boolean): Reaction =>
  kind === 'dropped' ? 'ask-dropped' : unsaved ? 'ask-imported' : 'apply';
