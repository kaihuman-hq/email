// Pure helpers of the delete proposals (v16 WP-B), tested in proposals-core.test.ts.

const NAME: Record<string, string> = { 'needs-answer': 'Needs answer', waiting: 'Waiting', feed: 'Feed', 'paper-trail': 'Records', all: 'every list' };

/** Confirm text for "Delete all" in a section of `view` (a container id or `all`). */
export function confirmText(n: number, view: string): string {
  const what = n === 1 ? 'the 1 conversation' : `all ${n} conversations`;
  return `Delete ${what} proposed in ${NAME[view] ?? view}? They go to Gmail’s Trash after the undo window.`;
}

/** Thread ids of rows that carry `data-proposed`, in order, without duplicates. */
export function proposedIds(rows: { thrid?: string; proposed?: string }[]): string[] {
  const out: string[] = [];
  for (const r of rows) if (r.proposed && r.thrid && !out.includes(r.thrid)) out.push(r.thrid);
  return out;
}

/** Toast text after a Keep (`keys` = keys the server paused). */
export function keptText(n: number, keys: string[]): string {
  const base = n === 1 ? 'Kept' : `Kept ${n}`;
  if (!keys.length) return base;
  const k = keys[0]!.replace(/^(from|stack|list|domain):/, '');
  return `${base} · similar mail paused 30 days (${k}${keys.length > 1 ? ` +${keys.length - 1}` : ''})`;
}
