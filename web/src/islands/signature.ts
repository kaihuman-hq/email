// Signature block in the composer body. Region = a line "-- " up to the quoted original
// (a ">" line or "On … wrote:") or the end. Mirrors `signature_span` in server/src/sender.
import htmx from 'htmx.org';

interface Sig { address: string; body: string; on_new: boolean; on_reply: boolean }

/** [start, end) of the signature region, or null. */
export function span(body: string): [number, number] | null {
  let pos = 0;
  let start = -1;
  for (const line of body.split(/(?<=\n)/)) {
    const l = line.replace(/[\r\n]+$/, '');
    if (start < 0) {
      if (l === '-- ') start = pos;
    } else if (l.startsWith('>') || (l.startsWith('On ') && l.endsWith('wrote:'))) {
      return [start, pos];
    }
    pos += line.length;
  }
  return start < 0 ? null : [start, body.length];
}

/** Start of the quoted original (where a new signature goes), else the end. */
function quoteStart(body: string): number {
  let pos = 0;
  for (const line of body.split(/(?<=\n)/)) {
    const l = line.replace(/[\r\n]+$/, '');
    if (l.startsWith('>') || (l.startsWith('On ') && l.endsWith('wrote:'))) return pos;
    pos += line.length;
  }
  return body.length;
}

/** Body with the signature replaced (or added / removed when `sig` is empty). Pure. */
export function swap(body: string, sig: string): string {
  const block = sig.trim() ? `-- \n${sig.trim()}\n` : '';
  const r = span(body);
  if (r) {
    const [a, b] = r;
    const before = body.slice(0, a);
    const after = body.slice(b);
    if (!block) {
      const rest = after.replace(/^\n+/, '');
      return (before.replace(/\n+$/, '') + (rest ? '\n\n' + rest : '')).replace(/^\s+$/, '');
    }
    return before + block + (after && !after.startsWith('\n') ? '\n' : '') + after;
  }
  if (!block) return body;
  const q = quoteStart(body);
  const head = body.slice(0, q).replace(/\s+$/, '');
  const tail = body.slice(q);
  return `${head}${head ? '\n\n' : '\n\n'}${block}${tail ? '\n' + tail : ''}`;
}

let cache: Promise<Sig[]> | null = null;
const load = (): Promise<Sig[]> =>
  (cache ??= fetch('/signatures', { headers: { Accept: 'application/json' } })
    .then((r) => (r.ok ? (r.json() as Promise<Sig[]>) : []), () => []));
document.body.addEventListener('signatures-changed', () => { cache = null; });

export function signature(el: HTMLElement): void {
  const form = el.closest('form');
  const sel = form?.querySelector<HTMLSelectElement>('select[name=from]');
  const body = form?.querySelector<HTMLTextAreaElement>('textarea[name=body]');
  if (!sel || !body) return;
  const reply = el.dataset.reply === 'true';
  const apply = async (initial: boolean): Promise<void> => {
    const all = await load();
    const s = all.find((x) => x.address.toLowerCase() === sel.value.toLowerCase());
    const text = s && (reply ? s.on_reply : s.on_new) ? s.body : '';
    // A first fill never touches a block the user already has; a From change swaps it.
    if (initial && span(body.value)) return;
    const next = swap(body.value, text);
    if (next === body.value) return;
    body.value = next;
    if (initial) body.setSelectionRange(0, 0);
  };
  sel.addEventListener('change', () => void apply(false));
  void apply(true);
}

/** Palette: Actions → Signatures. */
export const openSignatures = (): void => void htmx.ajax('get', '/signatures', '#pane');

/** Palette: Actions → Sending addresses (read-only list + how to add one). */
export const openIdentities = (): void => void htmx.ajax('get', '/identities', '#pane');
