// v21: hover actions are not in the list markup any more (half of every row's bytes). The shell holds
// one `<template id="row-actions">`; a row gets its copy when the pointer first comes over it, when
// `.hover` is handed to it (motion.ts) and after a morph of the hovered row. Invite rows keep the
// server overlay (calendar + mail sets). Clicks stay delegated on `[data-act]` (main.ts). Never on touch.

const tpl = (): HTMLTemplateElement | null => document.getElementById('row-actions') as HTMLTemplateElement | null;

/** Disabled state and titles from the row: Done in Done, Waiting in Waiting; stack heads say "stack". */
function fit(box: HTMLElement, row: HTMLElement): void {
  const head = row.classList.contains('stack-head');
  const container = row.dataset.container ?? row.closest<HTMLElement>('[data-container]')?.dataset.container ?? '';
  const of = head ? ' stack' : '';
  const set = (act: string, title: string, label: string, off: boolean, why: string) => {
    const b = box.querySelector<HTMLButtonElement>(`[data-act="${act}"]`);
    if (!b) return;
    b.disabled = off;
    b.title = off ? `${title} unavailable: ${why}` : title;
    b.setAttribute('aria-label', label);
  };
  set('done', `Done${of} (e)`, `Mark${of} done`, container === 'done', 'already done');
  set('waiting', `Waiting${of} (w)`, `Move${of} to Waiting`, container === 'waiting', 'already waiting');
  set('move', `Move${of} (m)`, `Move${of} to…`, false, '');
  set('label', `Label${of} (l)`, `Label${of}`, false, '');
  set('trash', `Delete${of} (#)`, `Delete${of}`, false, '');
}

/** Give a row its hover actions (once; invite rows and Screener rows have their own). */
export function ensureActions(row: Element | null): void {
  if (!(row instanceof HTMLElement) || !row.classList.contains('thread-row')) return;
  if (row.querySelector(':scope > .row-actions') || row.closest('.screener, li.leaving')) return;
  const t = tpl();
  if (!t) return;
  const box = (t.content.firstElementChild as HTMLElement).cloneNode(true) as HTMLElement;
  fit(box, row);
  row.append(box);
}

let touch = false;
export function initRowActions(): void {
  document.addEventListener('pointerover', (e) => {
    if (e.pointerType === 'touch' || e.pointerType === 'pen') { touch = true; return; }
    touch = false;
    ensureActions((e.target as Element).closest?.('.thread-row') ?? null);
  }, { passive: true });
  // A morph replaces the hovered row's children: the copy is gone, give it back.
  document.body.addEventListener('htmx:afterSettle', () => {
    if (touch) return;
    document.querySelectorAll('.thread-row:is(:hover, .hover)').forEach(ensureActions);
  });
}
