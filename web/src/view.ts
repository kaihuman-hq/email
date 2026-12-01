// View toggles: optional preview pane (remembered per browser) and the shortcut sheet.
import htmx from 'htmx.org';
import { isHead, stackOf } from './list';

const KEY = 'preview';
const app = () => document.getElementById('app');
const pane = () => document.getElementById('preview');
let shown = '';
let timer: ReturnType<typeof setTimeout> | undefined;

function note(text: string): void {
  const p = pane();
  if (!p) return;
  const d = document.createElement('div');
  d.className = 'preview-empty';
  d.textContent = text;
  p.replaceChildren(d);
}

function show(row: HTMLElement | null): void {
  const p = pane();
  if (!p || !p.offsetParent) return; // preview off or screen too narrow
  if (!row) { shown = ''; note('Nothing selected.'); return; }
  if (isHead(row)) {
    const st = stackOf(row);
    shown = '';
    note(`${row.querySelector('.sender')?.textContent ?? 'Stack'}: ${st?.querySelectorAll('.stack-items .thread-row').length ?? 0} conversations. Press → to expand, e to mark them all done.`);
    return;
  }
  const id = row.dataset.thrid;
  if (!id || (id === shown && p.querySelector('article'))) return;
  shown = id;
  void htmx.ajax('get', `/threads/${encodeURIComponent(id)}?preview=1`, '#preview');
}

function apply(on: boolean): void {
  app()?.classList.toggle('preview-on', on);
  document.querySelector('[data-preview-toggle]')?.setAttribute('aria-pressed', String(on));
  if (on) show(document.querySelector<HTMLElement>('#list .thread-row.selected'));
}

/** Show a row in the preview pane (when it is visible). */
export const showPreview = (row: HTMLElement | null): void => show(row);

export function togglePreview(): void {
  const on = !app()?.classList.contains('preview-on');
  try { localStorage.setItem(KEY, on ? '1' : '0'); } catch { /* private mode: session only */ }
  apply(on);
}

export function toggleHelp(): void {
  const d = document.getElementById('help') as HTMLDialogElement | null;
  if (!d) return;
  if (d.open) d.close();
  else d.showModal();
}

export function initView(): void {
  let on = false;
  try { on = localStorage.getItem(KEY) === '1'; } catch { /* default off */ }
  apply(on);
  document.addEventListener('cursor-change', (e) => {
    const row = (e as CustomEvent<HTMLElement>).detail;
    clearTimeout(timer);
    timer = setTimeout(() => show(row), 90);
  });
  document.addEventListener('click', (e) => {
    const el = e.target as Element;
    if (el.closest('[data-preview-toggle]')) togglePreview();
    if (el.closest('[data-help]') || el.id === 'help') toggleHelp();
  });
}
