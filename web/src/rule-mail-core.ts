// "Create rule from this email": pure parts (candidate choice, conditions, actions, name).
// Candidates come from the server (`GET /smart-rules?thread=`, `data-from-mail`).

export interface Cond { field: string; header?: string; op?: string; value: string; negate?: boolean }
export interface Act { type: string; label?: string; container?: string; value?: boolean; days?: number }
export interface Candidate { id: string; label: string; group?: string | null; checked: boolean; condition: Cond }
export interface FromMail { thread: string | number; sender?: string; candidates: Candidate[]; actions?: Act[] }

export const initialChosen = (cands: Candidate[]): Set<string> => new Set(cands.filter((x) => x.checked).map((x) => x.id));

/** Flip `id`; turning one on turns off the others of its group (subject is / contains). */
export function toggle(chosen: Set<string>, id: string, cands: Candidate[]): Set<string> {
  const cand = cands.find((x) => x.id === id);
  const out = new Set(chosen);
  if (!cand) return out;
  if (out.has(id)) { out.delete(id); return out; }
  if (cand.group) for (const o of cands) if (o.group === cand.group) out.delete(o.id);
  out.add(id);
  return out;
}

export const conditionsFor = (cands: Candidate[], chosen: Set<string>): Cond[] =>
  cands.filter((x) => chosen.has(x.id)).map((x) => ({ ...x.condition }));

export function actionsFor(label: string, done: boolean): Act[] {
  const out: Act[] = [];
  if (label.trim()) out.push({ type: 'add_label', label: label.trim() });
  if (done) out.push({ type: 'archive' });
  return out;
}

const show = (c: Cond): string => (c.op === 'regex' ? c.value.replace(/^@/, '').replace(/\$$/, '').replace(/\\(.)/g, '$1') : c.value);

/** "anna@shop.example → Receipts, Done"; `+ n` for further conditions. */
export function nameFor(cands: Candidate[], chosen: Set<string>, acts: Act[]): string {
  const conds = conditionsFor(cands, chosen);
  if (!conds.length) return '';
  const what = acts.map((a) => (a.type === 'add_label' ? a.label : a.type === 'archive' ? 'Done' : a.type)).filter(Boolean).join(', ');
  const head = show(conds[0]!) + (conds.length > 1 ? ` + ${conds.length - 1}` : '');
  return what ? `${head} → ${what}` : head;
}

/** True while an Add / Remove label action has no label: Create stays disabled. */
export const labelMissing = (acts: Act[]): boolean => acts.some((a) => /label/.test(a.type) && !(a.label ?? '').trim());
