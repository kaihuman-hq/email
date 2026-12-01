// Sender rules view: select-all / per-group selection and the bulk-bar state. Everything else
// (search, filters, bulk POST) is htmx markup from `server/src/web/rules_templates.rs`.
const boxes = (root: ParentNode) => [...root.querySelectorAll<HTMLInputElement>('#rules-bulk input[name=pattern]')];

function sync(): void {
  const form = document.getElementById('rules-bulk');
  if (!form) return;
  const all = boxes(form);
  const n = all.filter((b) => b.checked).length;
  form.querySelectorAll<HTMLButtonElement>('[data-rules-sel]').forEach((b) => { b.disabled = n === 0; });
  const count = form.querySelector('[data-rules-count]');
  if (count) count.textContent = n ? `${n} selected` : '';
  const head = form.querySelector<HTMLInputElement>('[data-rules-all]');
  if (head) { head.checked = n > 0 && n === all.length; head.indeterminate = n > 0 && n < all.length; }
}

export function initRules(): void {
  document.addEventListener('change', (e) => {
    const t = e.target as HTMLInputElement;
    if (!t.closest?.('#rules-bulk')) return;
    if (t.matches('[data-rules-all]')) boxes(document).forEach((b) => { b.checked = t.checked; });
    else if (t.matches('[data-rules-group]')) boxes(t.closest('details') ?? document).forEach((b) => { b.checked = t.checked; });
    sync();
  });
  // A swapped-in list starts with nothing selected.
  document.body.addEventListener('htmx:afterSwap', sync);
  // Clicking a group's checkbox must not toggle the <details>.
  document.addEventListener('click', (e) => {
    if ((e.target as Element).matches?.('[data-rules-group]')) e.stopPropagation();
  }, true);
}
