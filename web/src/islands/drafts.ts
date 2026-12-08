// Draft autosave (v15): compose / reply / forward forms keep what was typed in localStorage
// (per browser), restore it on reopen and drop it once the message is sent.
import { type Draft, draftKey, fresh, worthSaving } from '../draft-core';
import { span } from './signature';

const FIELDS = ['to', 'cc', 'bcc', 'subject', 'body'] as const;
const read = (k: string): Draft | null => {
  try { return JSON.parse(localStorage.getItem(k) ?? 'null') as Draft | null; } catch { return null; }
};
const write = (k: string, d: Draft | null): void => {
  try { if (d) localStorage.setItem(k, JSON.stringify(d)); else localStorage.removeItem(k); } catch { /* storage off */ }
};
/** Body without the signature block: a signature alone is not a draft. */
const own = (b: string): string => { const s = span(b); return s ? b.slice(0, s[0]) + b.slice(s[1]) : b; };

export function drafts(form: HTMLFormElement): void {
  const val = (n: string) => form.querySelector<HTMLInputElement>(`input[name=${n}]`)?.value ?? '';
  const key = draftKey(val('thread'), val('resend'));
  const field = (n: string) => form.querySelector<HTMLInputElement | HTMLTextAreaElement>(`[name=${n}]`);
  const initSubject = field('subject')?.value ?? '';
  const snap = (): Draft => ({
    to: field('to')?.value ?? '', cc: field('cc')?.value ?? '', bcc: field('bcc')?.value ?? '',
    subject: field('subject')?.value ?? '', body: field('body')?.value ?? '',
    mode: form.querySelector<HTMLInputElement>('input[name=mode]:checked')?.value ?? '', at: Date.now(),
  });

  const saved = read(key);
  if (fresh(saved, Date.now())) {
    if (saved.mode) {
      const r = form.querySelector<HTMLInputElement>(`input[name=mode][value="${CSS.escape(saved.mode)}"]`);
      if (r) r.checked = true;
    }
    for (const n of FIELDS) { const f = field(n); if (f) f.value = saved[n]; }
    note(form, key);
  } else if (saved) write(key, null);

  let timer = 0;
  const save = () => {
    clearTimeout(timer);
    timer = window.setTimeout(() => {
      if (!form.isConnected) return;
      const d = snap();
      write(key, worthSaving({ ...d, body: own(d.body) }, { body: '', subject: initSubject }) ? d : null);
    }, 400);
  };
  form.addEventListener('input', save);
  form.addEventListener('change', save);
  form.addEventListener('htmx:afterRequest', (e) => {
    if ((e as CustomEvent<{ successful?: boolean }>).detail?.successful) { clearTimeout(timer); write(key, null); }
  });
}

/** "Draft restored · Discard" above the footer; Discard empties the form and forgets the draft. */
function note(form: HTMLFormElement, key: string): void {
  const foot = form.querySelector('.sheet-foot');
  if (!foot) return;
  const p = document.createElement('p');
  p.className = 'draft-note muted small';
  p.setAttribute('role', 'status');
  p.textContent = 'Draft restored · ';
  const b = document.createElement('button');
  b.type = 'button';
  b.className = 'btn btn-ghost btn-sm';
  b.dataset.discardDraft = '';
  b.textContent = 'Discard';
  b.addEventListener('click', () => {
    write(key, null);
    form.reset();
    p.remove();
    // Re-run what listens for these: reply mode (title, fields), signature fill.
    const ev = () => new Event('change', { bubbles: true });
    form.querySelector('input[name=mode]:checked')?.dispatchEvent(ev());
    form.querySelector('select[name=from]')?.dispatchEvent(ev());
    form.querySelector<HTMLTextAreaElement>('textarea[name=body]')?.focus();
  });
  p.append(b);
  foot.before(p);
}
