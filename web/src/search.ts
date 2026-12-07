// Search (v11-b). The chip bar under the results is server-rendered (`search_templates.rs`) and
// every chip is a link to `/search?q=<edited query>`: the query text is the only state. Here:
// keep the search box in step with that query, an operator hint under the box (Tab / ↑↓ /
// Enter on a highlighted item, Esc hides), and palette commands.
import htmx from 'htmx.org';

type Hint = { op: string; desc: string };

const KEYS: Hint[] = [
  { op: 'from:', desc: 'sender address or name, from:me' },
  { op: 'to:', desc: 'recipient, to:me' },
  { op: 'cc:', desc: 'copied recipient' },
  { op: 'subject:', desc: 'words in the subject, subject:"two words"' },
  { op: 'in:', desc: 'inbox, done, trash, spam, sent, anywhere, a container' },
  { op: 'is:', desc: 'unread, read, starred, snoozed, muted, needs' },
  { op: 'has:attachment', desc: 'with an attachment' },
  { op: 'filename:', desc: 'attachment name, filename:pdf' },
  { op: 'category:', desc: 'sender category, category:finance' },
  { op: 'label:', desc: 'Gmail label' },
  { op: 'newer_than:', desc: '2d, 3m, 1y' },
  { op: 'older_than:', desc: '2d, 3m, 1y' },
  { op: 'after:', desc: 'YYYY-MM-DD' },
  { op: 'before:', desc: 'YYYY-MM-DD' },
  { op: 'sort:', desc: 'newest (default), oldest, relevance' },
];

const VALUES: Record<string, Hint[]> = {
  'in:': [
    ['inbox', 'everything but Done'], ['screener', ''], ['needs-answer', ''], ['waiting', ''], ['feed', ''],
    ['records', ''], ['done', 'also in:archive'], ['sent', 'threads I wrote in'], ['trash', ''], ['spam', 'reported spam'],
    ['anywhere', 'incl. trash and spam'],
  ].map(([v, desc]) => ({ op: `in:${v}`, desc: desc! })),
  'is:': [
    ['unread', ''], ['read', ''], ['starred', 'set aside'], ['snoozed', ''], ['muted', ''], ['needs', 'needs you'],
  ].map(([v, desc]) => ({ op: `is:${v}`, desc: desc! })),
  'has:': [{ op: 'has:attachment', desc: '' }],
  'sort:': [['newest', 'default'], ['oldest', ''], ['relevance', 'best match first']].map(([v, desc]) => ({ op: `sort:${v}`, desc: desc! })),
  'newer_than:': ['1d', '7d', '30d', '1y'].map((v) => ({ op: `newer_than:${v}`, desc: '' })),
  'older_than:': ['7d', '30d', '6m', '1y'].map((v) => ({ op: `older_than:${v}`, desc: '' })),
  'from:': [{ op: 'from:me', desc: 'mail I sent' }],
  'to:': [{ op: 'to:me', desc: 'mail addressed to me' }],
  'category:': ['finance', 'shopping', 'travel', 'dev', 'social', 'news', 'health', 'civic', 'personal', 'other', 'none'].map((v) => ({ op: `category:${v}`, desc: '' })),
};

/** Suggestions for the word being typed (pure). Empty word: none. */
export function hintsFor(word: string): Hint[] {
  const w = word.replace(/^-/, '').toLowerCase();
  if (!w) return [];
  const colon = w.indexOf(':');
  if (colon >= 0) {
    const key = w.slice(0, colon + 1);
    return (VALUES[key] ?? []).filter((h) => h.op.startsWith(w) && h.op !== w).slice(0, 8);
  }
  return KEYS.filter((h) => h.op.startsWith(w)).slice(0, 6);
}

const q = () => document.getElementById('q') as HTMLInputElement | null;

/** The word under the caret: [start, end). */
function wordAt(el: HTMLInputElement): [number, number] {
  const caret = el.selectionStart ?? el.value.length;
  const start = el.value.lastIndexOf(' ', caret - 1) + 1;
  const sp = el.value.indexOf(' ', caret);
  return [start, sp < 0 ? el.value.length : sp];
}

let box: HTMLElement | null = null;
let items: Hint[] = [];
let sel = -1;

function hide(): void {
  if (box) box.hidden = true;
  items = [];
  sel = -1;
}

function render(): void {
  if (!box) return;
  box.hidden = items.length === 0;
  box.replaceChildren();
  if (!items.length) return;
  const ul = document.createElement('ul');
  ul.setAttribute('role', 'listbox');
  items.forEach((h, i) => {
    const li = document.createElement('li');
    li.setAttribute('role', 'option');
    li.setAttribute('aria-selected', String(i === sel));
    const code = document.createElement('code');
    code.textContent = h.op;
    const d = document.createElement('span');
    d.textContent = h.desc;
    li.append(code, d);
    li.addEventListener('mousedown', (e) => { e.preventDefault(); accept(i); });
    ul.append(li);
  });
  const p = document.createElement('p');
  p.textContent = 'Tab completes · -word or -from: excludes · "quoted phrase"';
  box.append(ul, p);
}

function update(): void {
  const el = q();
  if (!el || document.activeElement !== el) return hide();
  const [s, e] = wordAt(el);
  items = hintsFor(el.value.slice(s, e));
  sel = Math.min(sel, items.length - 1);
  render();
}

function accept(i: number): void {
  const el = q();
  const h = items[i];
  if (!el || !h) return;
  const [s, e] = wordAt(el);
  const neg = el.value[s] === '-' ? '-' : '';
  const open = h.op.endsWith(':');
  const before = el.value.slice(0, s) + neg + h.op + (open ? '' : ' ');
  el.value = before + el.value.slice(e).replace(/^ /, '');
  el.setSelectionRange(before.length, before.length);
  sel = -1;
  // Complete operators search right away (htmx listens to `input`).
  if (!open) el.dispatchEvent(new Event('input', { bubbles: true }));
  update();
}

/** Run a chip of the search bar, or (no results shown) start a search with that operator. */
export function searchOp(token: string, op: string): void {
  const chip = document.querySelector<HTMLElement>(`#list nav.sfilters [data-f="${token}"]`);
  if (chip) { chip.click(); return; }
  const el = q();
  if (!el) return;
  el.value = `${el.value.trim()} ${op}`.trim();
  void htmx.ajax('get', `/search?q=${encodeURIComponent(el.value)}`, '#list');
}

/** All mail from one address: a `from:` search (palette, sender address in the thread header). */
export function searchFrom(addr: string): void {
  const a = addr.trim().toLowerCase();
  if (!a) return;
  const el = q();
  const query = `from:${a}`;
  if (el) el.value = query;
  document.getElementById('app')?.classList.remove('has-pane');
  document.getElementById('list')?.removeAttribute('inert');
  void htmx.ajax('get', `/search?q=${encodeURIComponent(query)}`, '#list');
}

document.addEventListener('click', (e) => {
  const a = (e.target as Element).closest?.<HTMLElement>('[data-from-sender]');
  if (!a || (e as MouseEvent).ctrlKey || (e as MouseEvent).metaKey) return;
  e.preventDefault();
  searchFrom(a.dataset.fromSender ?? '');
});

/** Sort the shown results (palette). */
export function searchSort(label: string): void {
  const b = [...document.querySelectorAll<HTMLElement>('#list nav.sfilters .seg')].find((x) => x.textContent?.trim() === label);
  if (b) b.click();
  else if (label !== 'Newest') searchOp('-', `sort:${label.toLowerCase()}`);
  else q()?.focus();
}

export function initSearch(): void {
  const el = q();
  if (!el) return;
  box = document.createElement('div');
  box.className = 'q-hint';
  box.hidden = true;
  box.id = 'q-hint';
  el.setAttribute('aria-controls', 'q-hint');
  el.closest('.search')?.append(box);
  el.addEventListener('input', update);
  el.addEventListener('click', update);
  el.addEventListener('blur', () => setTimeout(hide, 100));
  // Capture: runs before the box's own Escape (which leaves search).
  document.addEventListener('keydown', (e) => {
    if (e.target !== el || !items.length || box?.hidden) return;
    if (e.key === 'Tab' && !e.shiftKey) { e.preventDefault(); accept(sel < 0 ? 0 : sel); }
    else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      const n = items.length;
      sel = e.key === 'ArrowDown' ? (sel + 1 >= n ? -1 : sel + 1) : (sel < 0 ? n - 1 : sel - 1);
      render();
    } else if (e.key === 'Enter' && sel >= 0) { e.preventDefault(); accept(sel); }
    else if (e.key === 'Escape') { e.preventDefault(); e.stopImmediatePropagation(); hide(); }
  }, true);

  // Chips rewrite the query: show it in the box (not while typing there).
  document.body.addEventListener('htmx:afterSwap', (e) => {
    if (((e as CustomEvent).detail?.target as Element | undefined)?.id !== 'list') return;
    const bar = document.querySelector<HTMLElement>('#list nav.sfilters[data-search-q]');
    if (bar && document.activeElement !== el) el.value = bar.dataset.searchQ ?? '';
  });
}
