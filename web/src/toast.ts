// Short status toasts with an optional Undo action (z).
let timer: ReturnType<typeof setTimeout> | undefined;
let undoFn: (() => void) | undefined;

/**
 * `undo` adds an Undo button (key z). With `action` the button carries that label and key
 * instead and `fn` runs on click only (z does not trigger it).
 */
export function toast(msg: string, undo?: () => void, action?: { label: string; key: string }): void {
  const root = document.getElementById('toast-root');
  if (!root) return;
  clearTimeout(timer);
  undoFn = action ? undefined : undo;
  const el = document.createElement('div');
  el.className = 'toast';
  el.setAttribute('role', 'status');
  const body = document.createElement('span');
  body.className = 'toast-body';
  body.textContent = msg;
  el.append(body);
  if (undo) {
    const b = document.createElement('button');
    b.type = 'button';
    b.append(`${action?.label ?? 'Undo'} `, Object.assign(document.createElement('kbd'), { textContent: action?.key ?? 'z' }));
    b.addEventListener('click', action ? () => { el.remove(); undo(); } : runUndo);
    el.append(b);
  }
  root.replaceChildren(el);
  timer = setTimeout(() => {
    el.remove();
    if (undoFn === undo) undoFn = undefined;
  }, undo ? 8000 : 2500);
}

/** Run the pending undo, if any. Returns false when there is nothing to undo. */
export function runUndo(): boolean {
  const f = undoFn;
  if (!f) return false;
  undoFn = undefined;
  f();
  return true;
}
