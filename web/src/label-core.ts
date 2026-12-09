// Label picker order (v21 D1): exact match, prefix matches, substring matches, then
// "Create label <text>" last; the create row is first only when nothing matches.

export interface Ranked { name: string; create: boolean }

export function rankLabels(names: string[], query: string): Ranked[] {
  const q = query.trim();
  if (!q) return names.map((name) => ({ name, create: false }));
  const l = q.toLowerCase();
  const exact: string[] = [];
  const prefix: string[] = [];
  const sub: string[] = [];
  for (const n of names) {
    const t = n.toLowerCase();
    if (t === l) exact.push(n);
    else if (t.startsWith(l)) prefix.push(n);
    else if (t.includes(l)) sub.push(n);
  }
  const out = [...exact, ...prefix, ...sub].map((name) => ({ name, create: false }));
  if (!exact.length) out.push({ name: q, create: true });
  return out;
}
