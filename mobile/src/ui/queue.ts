// The reading order of the list the reader was opened from, so Done / Later can move on to the next
// thread (as the web's auto-advance). A small module store: the list sets it, the reader reads it.
let ids: string[] = [];

export function setQueue(next: string[]) { ids = next; }

/** The thread after `id` in the last list, skipping `id` itself; undefined at the end. */
export function nextAfter(id: string): string | undefined {
  const i = ids.indexOf(id);
  if (i < 0) return undefined;
  return ids[i + 1];
}
