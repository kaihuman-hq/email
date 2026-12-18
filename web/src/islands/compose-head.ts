// Compose redesign WP-1 (docs/plans/compose-plan.md 2.5): chip skin over each recipient field
// (the input value stays the truth), Cc / Bcc toggles, the inline "Details" fold and the From
// chip's "via" text + hint toggle. Loaded on demand by `recipients.ts`. CSS: compose-head.css.
import { hue, initial, parseList, removeAt } from '../recipients-core';

// Chip skin: when the field is not focused and has a value, `span.cx-chips` (aria-hidden) is
// painted over it and the row gets `.has-chips` (CSS hides the raw text). Focus shows the text.
function skin(input: HTMLInputElement): void {
  if (input.dataset.chips) return;
  input.dataset.chips = '1';
  const row = input.closest<HTMLElement>('.row');
  if (!row) return;
  const chips = document.createElement('span');
  chips.className = 'cx-chips';
  chips.setAttribute('aria-hidden', 'true');
  input.after(chips);

  const paint = () => {
    const list = document.activeElement === input ? [] : parseList(input.value);
    row.classList.toggle('has-chips', list.length > 0);
    chips.replaceChildren(...list.map((r, i) => {
      const c = document.createElement('span');
      c.className = 'cx-chip';
      c.title = r.name ? `${r.name} <${r.addr}>` : r.addr;
      const av = document.createElement('span');
      av.className = 'cx-av';
      av.style.setProperty('--h', String(hue(r.addr)));
      av.textContent = initial(r.name || r.addr);
      const t = document.createElement('span');
      t.className = 'cx-chip-t';
      t.textContent = r.name || r.addr;
      const x = document.createElement('button');
      x.type = 'button';
      x.className = 'cx-x';
      x.tabIndex = -1;
      x.textContent = '×';
      x.dataset.i = String(i);
      c.append(av, t, x);
      return c;
    }));
  };
  // Drafts, resend and Reply all set `.value` without an event: repaint on every set.
  const desc = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value');
  if (desc?.get && desc.set) {
    const { get, set } = desc;
    Object.defineProperty(input, 'value', {
      configurable: true,
      get() { return get.call(this) as string; },
      set(v: string) { set.call(this, v); paint(); },
    });
  }
  chips.addEventListener('mousedown', (e) => {
    e.preventDefault();
    const x = (e.target as HTMLElement).closest<HTMLElement>('.cx-x');
    if (x) {
      input.value = removeAt(input.value, Number(x.dataset.i));
      input.dispatchEvent(new Event('input', { bubbles: true }));
      return;
    }
    input.focus();
  });
  input.addEventListener('focus', paint);
  input.addEventListener('blur', paint);
  input.addEventListener('input', () => { if (document.activeElement !== input) paint(); });
  paint();
}

function head(form: HTMLFormElement): void {
  if (form.dataset.cxHead) return;
  form.dataset.cxHead = '1';
  const rowOf = (k: string) => form.querySelector<HTMLElement>(`.cx-${k}`);
  form.querySelectorAll<HTMLButtonElement>('button[data-cx-show]').forEach((b) => {
    const row = rowOf(b.dataset.cxShow ?? '');
    const input = row?.querySelector<HTMLInputElement>('input');
    if (!row || !input) return;
    b.addEventListener('click', (e) => {
      e.preventDefault();
      row.classList.add('open');
      b.setAttribute('aria-expanded', 'true');
      input.focus();
    });
    // An emptied row folds away again once focus leaves it.
    input.addEventListener('blur', () => {
      if (input.value.trim()) return;
      row.classList.remove('open');
      b.setAttribute('aria-expanded', 'false');
    });
  });
  const details = form.querySelector<HTMLButtonElement>('button[data-cx-details]');
  details?.addEventListener('click', (e) => {
    e.preventDefault();
    const on = form.classList.toggle('details');
    details.setAttribute('aria-expanded', String(on));
  });
  const hintBtn = form.querySelector<HTMLButtonElement>('button[data-cx-hint]');
  hintBtn?.addEventListener('click', (e) => {
    e.preventDefault();
    const on = !!hintBtn.closest('.cx-from')?.classList.toggle('hint-open');
    hintBtn.setAttribute('aria-expanded', String(on));
  });
  const from = form.querySelector<HTMLSelectElement>('select[name=from]');
  const via = form.querySelector<HTMLElement>('[data-cx-via]');
  if (from && via) {
    const sync = () => { via.textContent = from.selectedOptions[0]?.dataset.via ?? ''; };
    from.addEventListener('change', sync);
    sync();
  }
}

export function composeHead(form: HTMLFormElement): void {
  if (!form.isConnected) return;
  form.querySelectorAll<HTMLInputElement>('input[data-recipients]').forEach(skin);
  head(form);
}
