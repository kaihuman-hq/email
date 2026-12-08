// Compose extras (islands/compose-extra): send later in the compose footer, the Scheduled page
// and the "Scheduled for…" toast. One island entry; the element decides what it is.
import htmx from 'htmx.org';
import { toast } from '../toast';
import { closeReader, currentThread } from './actions';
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

// ── Snippets: `;name` + Space/Tab expands in the message body ─────────────────────────────────
interface Snip { name: string; body: string }
let snips: Promise<Snip[]> | null = null;
let known: Snip[] = [];
const loadSnips = (): Promise<Snip[]> =>
  (snips ??= fetch('/snippets', { headers: { Accept: 'application/json' } })
    .then((r) => (r.ok ? (r.json() as Promise<Snip[]>) : []))
    .catch(() => [])
    .then((l) => (known = l)));
// Saving or deleting on the Snippets page (HX-Trigger) makes the next compose fetch again.
document.body.addEventListener('snippets-changed', () => { snips = null; void loadSnips(); });

const TRIGGER = /(^|\s);([a-z0-9_-]*)$/;

/** First name of the first To recipient: the display name's first word, else the text before "@". */
export function firstName(to: string): string {
  const first = to.split(/[,;]/)[0]?.trim() ?? '';
  const angle = /^"?([^"<]*?)"?\s*<([^>]*)>/.exec(first);
  const display = angle?.[1]?.trim() ?? '';
  const addr = angle?.[2] ?? first;
  const word = display && !display.includes('@') ? display.split(/\s+/)[0]! : addr.split('@')[0]!;
  return word ? word.charAt(0).toUpperCase() + word.slice(1) : '';
}

export function expand(body: string, to: string, now = new Date()): string {
  const first = firstName(to);
  const date = now.toLocaleDateString(undefined, { year: 'numeric', month: 'long', day: 'numeric' });
  return body.replace(/\{first\}/g, first || '{first}').replace(/\{date\}/g, date);
}

function insertText(ta: HTMLTextAreaElement, from: number, text: string): void {
  ta.setSelectionRange(from, ta.selectionEnd);
  // execCommand keeps the browser's undo stack; setRangeText is the fallback.
  if (!document.execCommand('insertText', false, text)) {
    ta.setRangeText(text, from, ta.selectionEnd, 'end');
    ta.dispatchEvent(new Event('input', { bubbles: true }));
  }
}

function snippets(form: HTMLFormElement): void {
  const ta = form.querySelector<HTMLTextAreaElement>('textarea[name=body]');
  const to = form.querySelector<HTMLInputElement>('input[name=to]');
  if (!ta) return;
  void loadSnips();
  const hint = document.createElement('div');
  hint.className = 'snip-hint';
  hint.setAttribute('aria-live', 'polite');
  hint.hidden = true;
  ta.after(hint);
  const before = () => (ta.selectionStart === ta.selectionEnd ? ta.value.slice(0, ta.selectionStart) : '');
  ta.addEventListener('keydown', (e) => {
    if ((e.key !== ' ' && e.key !== 'Tab') || e.shiftKey || e.ctrlKey || e.metaKey || e.altKey || e.isComposing) return;
    const m = TRIGGER.exec(before());
    const sn = m && known.find((k) => k.name === m[2]);
    if (!m || !sn) return;
    e.preventDefault(); // Tab must not move focus; Space is swallowed by the expansion
    insertText(ta, ta.selectionStart - m[2]!.length - 1, expand(sn.body, to?.value ?? ''));
    hint.hidden = true;
  });
  const showHint = () => {
    const m = TRIGGER.exec(before());
    const hits = m ? known.filter((k) => k.name.startsWith(m[2]!)).slice(0, 5) : [];
    hint.hidden = !hits.length;
    hint.replaceChildren(
      ...hits.map((k) => {
        const row = document.createElement('div');
        const code = Object.assign(document.createElement('code'), { textContent: ';' + k.name });
        const flat = k.body.replace(/\s+/g, ' ');
        row.append(code, ' ', flat.length > 60 ? flat.slice(0, 60) + '…' : flat);
        return row;
      }),
    );
  };
  ta.addEventListener('input', showHint);
  ta.addEventListener('keyup', (e) => { if (e.key.startsWith('Arrow')) showHint(); });
  ta.addEventListener('blur', () => { hint.hidden = true; });
}

async function sched(btn: HTMLElement): Promise<void> {
  const id = btn.closest<HTMLElement>('[data-id]')?.dataset.id;
  if (!id) return;
  const kind = btn.dataset.sched;
  const cancel = kind === 'cancel';
  const discard = kind === 'discard';
  const base = `/outbox/${encodeURIComponent(id)}`;
  const url = discard ? `${base}/failed` : cancel ? base : `${base}/send-now`;
  let ok = false;
  try {
    ok = (await fetch(url, { method: cancel || discard ? 'DELETE' : 'POST' })).ok;
  } catch { /* reported below */ }
  if (discard) toast(ok ? 'Failed send discarded' : 'Could not discard');
  else toast(ok ? (cancel ? 'Scheduled send cancelled' : 'Sending now') : 'Too late: it is already on its way');
  void htmx.ajax('get', '/outbox/scheduled', '#pane');
}

function scheduledPage(el: HTMLElement): void {
  el.addEventListener('click', (e) => {
    const b = (e.target as Element).closest<HTMLElement>('[data-sched]');
    if (b) void sched(b);
  });
}

/** The muted line under From names the account that sends; it follows the select. */
function fromHint(form: HTMLFormElement): void {
  const sel = form.querySelector<HTMLSelectElement>('select[name=from]');
  const hint = form.querySelector<HTMLElement>('[data-from-hint]');
  if (!sel || !hint) return;
  sel.addEventListener('change', () => {
    hint.textContent = sel.selectedOptions[0]?.dataset.hint ?? '';
  });
}

export function composeExtra(el: HTMLElement): void {
  if (el.hasAttribute('data-scheduled-toast')) {
    setTimeout(() => el.remove(), 8000);
  } else if (el.id === 'scheduled') {
    scheduledPage(el);
  } else if (el.classList.contains('send-later')) {
    sendLater(el);
    const form = el.closest('form');
    if (form) {
      snippets(form);
      fromHint(form);
    }
  } else if (el.id === 'snippets') {
    el.addEventListener('click', (e) => {
      const row = (e.target as Element).closest<HTMLElement>('.snip-row');
      if (!row || !(e.target as Element).closest('[data-snip=edit]')) return;
      const f = el.querySelector<HTMLFormElement>('.snip-form');
      if (!f) return;
      f.querySelector<HTMLInputElement>('[name=name]')!.value = row.dataset.name ?? '';
      const t = f.querySelector<HTMLTextAreaElement>('[name=body]')!;
      t.value = row.querySelector('.snip-body')?.textContent ?? '';
      t.focus();
    });
  }
}

// ── One-click unsubscribe (Shift O, thread button, palette) ──────────────────────────────────────
const CONFIRM_MS = 8000;
let pendingUnsub: { thrid: string; until: number } | undefined;

/**
 * Unsubscribe from the open thread or the cursor row (or `id`), then it is in Done.
 * Two steps: the first call asks in a toast; U again or the toast button confirms.
 */
export async function unsubscribe(id?: string): Promise<void> {
  const thrid = id ?? currentThread()?.id;
  if (!thrid) return;
  if (!(pendingUnsub && pendingUnsub.thrid === thrid && Date.now() < pendingUnsub.until)) {
    // Ask only when there is something to do.
    const m = await fetch(`/threads/${encodeURIComponent(thrid)}/unsubscribe`, { headers: { Accept: 'application/json' } })
      .then((x) => (x.ok ? (x.json() as Promise<{ method?: string | null; to?: string; subject?: string; body?: string; host?: string }>) : null), () => null);
    if (!m?.method) return toast('No unsubscribe link in this conversation');
    pendingUnsub = { thrid, until: Date.now() + CONFIRM_MS };
    // Show the real target: the list header is sender-controlled.
    const what = m.method === 'mailto'
      ? `Send mail to ${m.to} · "${m.subject}"${m.body ? ` · "${m.body}"` : ''}`
      : `Unsubscribe via ${m.host || 'the sender'}`;
    return toast(`${what}?`, () => { void unsubscribe(thrid); }, { label: 'Confirm', key: 'O' });
  }
  pendingUnsub = undefined;
  let r: Response;
  try {
    r = await fetch(`/threads/${encodeURIComponent(thrid)}/unsubscribe`, { method: 'POST', headers: { Accept: 'application/json', 'HX-Request': 'true' } });
  } catch {
    return toast('Could not unsubscribe: no connection.');
  }
  if (r.status === 400) return toast('No unsubscribe link in this conversation');
  if (!r.ok) return toast('Could not unsubscribe: the sender did not accept the request.');
  const d = (await r.json().catch(() => ({}))) as { method?: string; url?: string };
  if (d.method === 'link' && d.url) {
    // The sender wants a click on their page: hand it to the browser, never to this app's origin.
    const w = window.open(d.url, '_blank', 'noopener,noreferrer');
    toast(w ? 'Unsubscribe page opened · moved to Done' : `Moved to Done · open ${new URL(d.url).host} to finish unsubscribing`);
  } else {
    toast('Unsubscribed · moved to Done');
  }
  closeReader();
  htmx.trigger(document.body, 'list-stale');
  htmx.trigger(document.body, 'mail-changed');
}

document.addEventListener('click', (e) => {
  const b = (e.target as Element).closest<HTMLElement>('[data-unsub]');
  if (b) void unsubscribe(b.dataset.unsub);
});

/** Palette: Actions → Snippets. */
export const openSnippets = (): void => void htmx.ajax('get', '/snippets', '#pane');

/** Palette: Go to → Scheduled. */
export const openScheduled = (): void => void htmx.ajax('get', '/outbox/scheduled', '#pane');
