// Which messages of a thread are open, folded to one line, or gathered into a paper "stack edge".
// Open: the newest, every unread one and any the reader opened. The rest fold; a run of 4+ folded
// messages keeps its last one as a line and gathers the others under "N earlier".

export interface FoldMsg { id: string; read: boolean }

export type Segment =
  | { kind: 'open'; id: string }
  | { kind: 'fold'; id: string }
  | { kind: 'stack'; key: string; ids: string[] };

/** Runs shorter than this stay as lines. */
export const STACK_MIN = 4;

export function foldPlan(msgs: FoldMsg[], opened: ReadonlySet<string> = new Set(), expanded: ReadonlySet<string> = new Set()): Segment[] {
  const out: Segment[] = [];
  let run: string[] = [];
  const flush = () => {
    if (run.length >= STACK_MIN && !expanded.has(run[0])) {
      out.push({ kind: 'stack', key: run[0], ids: run.slice(0, -1) });
      out.push({ kind: 'fold', id: run[run.length - 1] });
    } else {
      for (const id of run) out.push({ kind: 'fold', id });
    }
    run = [];
  };
  msgs.forEach((m, i) => {
    const open = i === msgs.length - 1 || !m.read || opened.has(m.id);
    if (open) { flush(); out.push({ kind: 'open', id: m.id }); } else run.push(m.id);
  });
  flush();
  return out;
}

const QUOTE_HEAD = /^on .{4,200}wrote:?$/i;

/** First lines worth reading: no quotes, no "On … wrote:", stops at a signature ("-- "). */
export function excerpt(text: string, max = 140): string {
  const lines: string[] = [];
  for (const raw of text.replace(/\r\n/g, '\n').split('\n')) {
    if (raw === '-- ' || raw.trim() === '--') break;
    const l = raw.trim();
    if (!l || l.startsWith('>') || QUOTE_HEAD.test(l)) continue;
    lines.push(l);
    if (lines.join(' ').length >= max) break;
  }
  const s = lines.join(' ').replace(/\s+/g, ' ').trim();
  return s.length > max ? `${s.slice(0, max - 1).trimEnd()}…` : s;
}

/** Up to `n` distinct names in order of appearance (for the stack edge's line). */
export function names(list: string[], n = 3): { shown: string[]; more: number } {
  const seen: string[] = [];
  for (const x of list) if (!seen.includes(x)) seen.push(x);
  return { shown: seen.slice(0, n), more: Math.max(0, seen.length - n) };
}
