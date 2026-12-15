// Recent searches: newest first, no case-insensitive duplicates, at most 8.
export const MAX_RECENT = 8;

export function add(list: string[], q: string): string[] {
  const t = q.trim();
  if (!t) return list;
  const k = t.toLowerCase();
  return [t, ...list.filter((x) => x.toLowerCase() !== k)].slice(0, MAX_RECENT);
}
