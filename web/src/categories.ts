// Sender categories view (`#categories`): keyboard-first assignment. Active only while the
// page is in the DOM. Capture phase, so these keys win over the list shortcuts.
import htmx from 'htmx.org';
import { toast } from './toast';
import { lists } from './list-cache.ts';
import { KEYMAP, remap } from './keymap';
import { translateKey } from './keymap-core';
import { clampIndex, keyAction, pressedIn, searchHash, setBody, toastText } from './categories-core';

const page = () => document.getElementById('categories');
const body = () => document.getElementById('cat-body');
const rows = () => Array.from(document.querySelectorAll<HTMLElement>('#categories li.cat-row'));
const typing = (t: EventTarget | null): boolean => {
  const el = t as HTMLElement | null;
  return !!el && (/^(INPUT|TEXTAREA|SELECT)$/.test(el.tagName) || el.isContentEditable);
};

let idx = 0;

/** fix3: a row's ten buttons are copied from `template#cat-set-tpl` when it gets the cursor or the
 * pointer (100 rows of masked buttons were most of the `g c` paint). */
function ensureSet(row: HTMLElement | null | undefined): void {
  const set = row?.querySelector<HTMLElement>(':scope > .cat-set');
  if (!row || !set || set.firstElementChild) return;
  const t = document.getElementById('cat-set-tpl') as HTMLTemplateElement | null;
  if (!t) return;
  const copy = t.content.cloneNode(true) as DocumentFragment;
  copy.querySelectorAll<HTMLElement>('[data-set]').forEach((b) => b.setAttribute('aria-pressed', String(pressedIn(b.dataset.set!, row.dataset))));
  set.append(copy);
}

function paint(scroll = true): void {
  const r = rows();
  idx = clampIndex(idx, r.length);
  r.forEach((x, i) => x.classList.toggle('cursor', i === idx));
  ensureSet(r[idx]);
  if (scroll) r[idx]?.scrollIntoView({ block: 'nearest' });
}

function cursorRow(): HTMLElement | null {
  return rows()[idx] ?? null;
}

function hidden(name: string): string {
  return document.querySelector<HTMLInputElement>(`#cat-form input[name=${name}]`)?.value ?? '';
}

async function assign(patterns: string[], category: string): Promise<void> {
  const target = body();
  if (!target || !patterns.length) return;
  const res = await fetch('/categories/set', {
    method: 'POST',
    headers: { 'Content-Type': 'application/x-www-form-urlencoded', 'HX-Request': 'true', 'HX-Target': 'cat-body' },
    body: setBody(patterns, category, hidden('cat'), hidden('q')),
    credentials: 'same-origin',
  });
  if (res.status === 401) { location.href = '/login'; return; }
  if (!res.ok) { toast((await res.text()).trim().slice(0, 120) || 'Could not set the category'); return; }
  target.innerHTML = await res.text();
  // The response carries a fresh filter bar (`hx-swap-oob`); fetch does not apply it, so do it here.
  const bar = target.querySelector<HTMLElement>('#cat-filter[hx-swap-oob]');
  if (bar) {
    bar.remove();
    bar.removeAttribute('hx-swap-oob');
    const old = document.getElementById('cat-filter');
    if (old) { old.replaceWith(bar); htmx.process(bar); }
  }
  htmx.process(target);
  paint();
  toast(toastText(category, patterns));
  // fix2: the cached copy of `/categories` (list cache) is stale now; the next `g c` fetches.
  lists.drop('/categories');
  htmx.trigger(document.body, 'mail-changed');
}

/** Picked rows, or the cursor row. */
function subjects(): HTMLElement[] {
  const picked = rows().filter((r) => r.classList.contains('picked'));
  const c = cursorRow();
  return picked.length ? picked : c ? [c] : [];
}

const addrs = (rs: HTMLElement[]): string[] => rs.map((r) => r.dataset.addr ?? '').filter(Boolean);

function setCategory(category: string, domain: boolean): void {
  const rs = subjects();
  if (domain) {
    const doms = new Set<string>();
    for (const r of rs) if (r.dataset.domain && r.dataset.freemail === undefined) doms.add(`@${r.dataset.domain}`);
    if (!doms.size) { toast('Free-mail domains cannot be set as a whole'); return; }
    void assign([...doms], category);
  } else void assign(addrs(rs), category);
}

let gAt = 0; // time of the last bare `g`

function onKey(e: KeyboardEvent): void {
  if (!page() || e.metaKey || e.ctrlKey || e.altKey || e.isComposing) return;
  if (document.querySelector('dialog[open], .palette-backdrop:not([hidden])')) return;
  if (typing(e.target) || (e.target as Element | null)?.closest?.('button, a[href], summary') && e.key === 'Enter') return;
  // `g` starts a go-to chord (`islands/keys.ts`); its second key (`g k` = calendar) is not ours (C9).
  if (e.key === 'g') { gAt = Date.now(); return; }
  if (Date.now() - gAt < 1500) { gAt = 0; return; }
  // Key remap (namespace `categories`): a target acts as the original key, a freed original is swallowed.
  const t = e.key.length === 1 && !/^\d$/.test(e.key) ? translateKey(e.key, remap(), KEYMAP, 'categories') : e.key;
  if (t === 'dead') { e.preventDefault(); e.stopImmediatePropagation(); return; }
  const a = keyAction(t === e.key ? e : { key: t, code: e.code, shiftKey: false });
  if (!a) return;
  e.preventDefault();
  e.stopImmediatePropagation();
  const c = cursorRow();
  switch (a.kind) {
    case 'move': idx += a.delta; paint(); break;
    case 'pick': c?.classList.toggle('picked'); syncPick(c); break;
    case 'set': setCategory(a.category, a.domain); break;
    case 'accept': {
      const s = c?.dataset.suggest;
      if (s) void assign([c!.dataset.addr!], s);
      break;
    }
    case 'clear': setCategory('clear', false); break;
    case 'open': if (c?.dataset.addr) location.hash = searchHash(c.dataset.addr); break;
    case 'search': document.getElementById('cat-q')?.focus(); break;
  }
}

function syncPick(r: HTMLElement | null): void {
  const box = r?.querySelector<HTMLInputElement>('input[type=checkbox]');
  if (box && r) box.checked = r.classList.contains('picked');
}

function onClick(e: MouseEvent): void {
  const el = e.target as Element;
  const row = el.closest<HTMLElement>('#categories li.cat-row');
  if (!row) return;
  idx = rows().indexOf(row);
  const btn = el.closest<HTMLElement>('.cat-btn, .cat-domain');
  if (btn) {
    e.preventDefault();
    paint(false);
    // A click acts on its own row only, whatever is picked.
    row.classList.remove('picked');
    if (btn.classList.contains('cat-domain')) {
      if (row.dataset.freemail !== undefined) return;
      const cur = row.dataset.cat || row.dataset.suggest || '';
      const set = btn.dataset.setDomain || cur;
      if (set) void assign([`@${row.dataset.domain}`], set);
      return;
    }
    const set = btn.dataset.set;
    if (set) void assign([row.dataset.addr!], set);
    return;
  }
  if (el.closest('input[type=checkbox]')) {
    window.setTimeout(() => { row.classList.toggle('picked', !!el.closest<HTMLInputElement>('input')?.checked); }, 0);
    return;
  }
  paint(false);
}

export function initCategories(): void {
  document.addEventListener('keydown', onKey, true);
  document.addEventListener('click', onClick);
  document.addEventListener('pointerover', (e) => {
    if (e.pointerType !== 'touch') ensureSet((e.target as Element).closest?.<HTMLElement>('#categories li.cat-row'));
  }, { passive: true });
  // fix2: `/categories` paints a cached copy first, then the answer morphs in. A swap into a list that
  // already showed this page keeps the cursor row and picks (by address); a new visit starts at row 1.
  let keep: { addr?: string; picked: Set<string> } | null = null;
  document.body.addEventListener('htmx:beforeSwap', (e) => {
    const t = (e as CustomEvent).detail?.target as Element | undefined;
    if (t?.id !== 'list' || !page()) return;
    const r = rows();
    keep = { addr: r[idx]?.dataset.addr, picked: new Set(r.filter((x) => x.classList.contains('picked')).map((x) => x.dataset.addr!)) };
  });
  document.body.addEventListener('htmx:afterSwap', (e) => {
    const t = (e as CustomEvent).detail?.target as Element | undefined;
    const k = t?.id === 'list' ? keep : null;
    if (t?.id === 'list') keep = null;
    if (!page() || !t) return;
    if (t.id === 'list') {
      const r = rows();
      const at = k?.addr ? r.findIndex((x) => x.dataset.addr === k.addr) : -1;
      idx = at >= 0 ? at : 0;
      for (const x of r) {
        const on = !!k?.picked.has(x.dataset.addr!);
        x.classList.toggle('picked', on);
        const box = x.querySelector<HTMLInputElement>('input[type=checkbox]');
        if (box) box.checked = on;
      }
      paint(false);
    }
    else if (t.id === 'cat-body') { idx = 0; paint(false); }
  });
  // Page already present (reload with `#categories`) once htmx has swapped it in.
  document.body.addEventListener('htmx:load', () => { if (page()) paint(false); });
}
