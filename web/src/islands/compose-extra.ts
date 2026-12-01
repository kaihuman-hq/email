// Compose extras (islands/compose-extra): send later in the compose footer, the Scheduled page
// and the "Scheduled for…" toast. One island entry; the element decides what it is.
import htmx from 'htmx.org';
import { toast } from '../toast';
import { describe, parseWhen, sendPresets as presets } from '../when';

interface ConfigDetail { parameters: Record<string, string> }

/** Send time chosen in the footer, as a Date (null = send now; undefined = invalid custom input). */
function chosen(select: HTMLSelectElement, custom: HTMLInputElement, now: Date): Date | null | undefined {
  if (select.value === 'now') return null;
  if (select.value === 'custom') return parseWhen(custom.value, now) ?? undefined;
  return presets(now).find((p) => p.id === select.value)?.date ?? undefined;
}

function sendLater(el: HTMLElement): void {
  const form = el.closest('form');
  const select = el.querySelector<HTMLSelectElement>('select');
  const custom = el.querySelector<HTMLInputElement>('[data-when-input]');
  const note = el.querySelector<HTMLElement>('[data-when-note]');
  const hidden = el.querySelector<HTMLInputElement>('input[name=send_at]');
  if (!form || !select || !custom || !note || !hidden) return;

  const fill = () => {
    const keep = select.value;
    const custom_opt = select.querySelector('option[value=custom]');
    select.querySelectorAll('option[data-preset]').forEach((o) => o.remove());
    for (const p of presets(new Date())) {
      const o = Object.assign(document.createElement('option'), { value: p.id, textContent: p.label });
      o.dataset.preset = '1';
      select.insertBefore(o, custom_opt);
    }
    select.value = [...select.options].some((o) => o.value === keep) ? keep : 'now';
  };
  const update = () => {
    const d = chosen(select, custom, new Date());
    custom.hidden = select.value !== 'custom';
    note.textContent = d === undefined ? (custom.value.trim() ? 'Not understood' : '') : d ? describe(d) : '';
    note.classList.toggle('bad', d === undefined && !!custom.value.trim());
    hidden.value = d ? String(Math.floor(d.getTime() / 1000)) : '';
  };
  fill();
  update();
  select.addEventListener('focus', fill);
  select.addEventListener('change', () => {
    update();
    if (select.value === 'custom') custom.focus();
  });
  custom.addEventListener('input', update);
  custom.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && !e.metaKey && !e.ctrlKey) { e.preventDefault(); update(); form.querySelector<HTMLElement>('textarea[name=body]')?.focus(); }
  });
  // The time is read when the request is built, so "in 1 hour" means 1 hour from the click.
  form.addEventListener('htmx:configRequest', (e) => {
    if (e.target !== form) return;
    const d = chosen(select, custom, new Date());
    if (d === undefined) {
      e.preventDefault();
      toast('Send time not understood: try 3h, fri 9 or 2026-12-24 09:30.');
      custom.focus();
      return;
    }
    const v = d ? String(Math.floor(d.getTime() / 1000)) : '';
    hidden.value = v;
    if (v) (e as CustomEvent<ConfigDetail>).detail.parameters.send_at = v;
  });
  // Ctrl/⌘+Shift+Enter: choose when to send instead of sending (capture: before the composer's Ctrl+Enter).
  form.addEventListener(
    'keydown',
    (e) => {
      if ((e.metaKey || e.ctrlKey) && e.shiftKey && e.key === 'Enter') {
        e.preventDefault();
        e.stopImmediatePropagation();
        select.focus();
      }
    },
    true,
  );
}

async function sched(btn: HTMLElement): Promise<void> {
  const id = btn.closest<HTMLElement>('[data-id]')?.dataset.id;
  if (!id) return;
  const cancel = btn.dataset.sched === 'cancel';
  const url = cancel ? `/outbox/${encodeURIComponent(id)}` : `/outbox/${encodeURIComponent(id)}/send-now`;
  let ok = false;
  try {
    ok = (await fetch(url, { method: cancel ? 'DELETE' : 'POST' })).ok;
  } catch { /* reported below */ }
  toast(ok ? (cancel ? 'Scheduled send cancelled' : 'Sending now') : 'Too late: it is already on its way');
  void htmx.ajax('get', '/outbox/scheduled', '#pane');
}

function scheduledPage(el: HTMLElement): void {
  el.addEventListener('click', (e) => {
    const b = (e.target as Element).closest<HTMLElement>('[data-sched]');
    if (b) void sched(b);
  });
}

export function composeExtra(el: HTMLElement): void {
  if (el.hasAttribute('data-scheduled-toast')) {
    setTimeout(() => el.remove(), 8000);
  } else if (el.id === 'scheduled') {
    scheduledPage(el);
  } else if (el.classList.contains('send-later')) {
    sendLater(el);
  }
}

/** Palette: Go to → Scheduled. */
export const openScheduled = (): void => void htmx.ajax('get', '/outbox/scheduled', '#pane');
