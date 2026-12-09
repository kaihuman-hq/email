// Draft autosave (v15): compose / reply / forward forms keep what was typed in localStorage
// (per browser), restore it on reopen and drop it once the message is sent.
// v22 WP-C: the server keeps a copy too (`/drafts/{key}`), so a draft follows to other devices.
// localStorage stays the first write (offline safe); the server write is debounced (2 s) and
// flushed with `keepalive` when the page is hidden. Merge rule: `reconcile` in draft-core.ts.
import { type Draft, type ServerDraft, debounce, draftKey, draftMode, fresh, fromServer, reconcile, serverKey, toServer, worthSaving } from '../draft-core';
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

  const opened = form.querySelector<HTMLInputElement>('input[name=mode]:checked')?.value ?? '';
  const fill = (d: Draft) => {
    // An explicit Reply all / Forward wins over the draft's mode; then only the text comes back.
    const m = draftMode(opened, d.mode);
    if (m !== opened) {
      const r = form.querySelector<HTMLInputElement>(`input[name=mode][value="${CSS.escape(m)}"]`);
      if (r) r.checked = true;
    }
    for (const n of m === d.mode ? FIELDS : (['body'] as const)) { const f = field(n); if (f) f.value = d[n]; }
  };
  const blank = snap();
  const sk = serverKey(key);
  const url = '/drafts/' + encodeURIComponent(sk);
  let typed = false;
  let dirty = false; // a user edit not yet sent to the server
  let onServer = false;

  const saved = read(key);
  const local = fresh(saved, Date.now()) ? saved : null;
  if (local) { fill(local); note(form, key, () => remove()); } else if (saved) write(key, null);

  /** Server write of what localStorage holds now (or a delete when nothing is worth keeping). */
  const push = (keepalive = false) => {
    dirty = false;
    const d = read(key);
    if (!d) { if (onServer) remove(keepalive); return; }
    const at = d.at;
    void fetch(url, {
      method: 'PUT', keepalive, headers: { 'content-type': 'application/json' }, body: JSON.stringify(toServer(d)),
    }).then(async (r) => {
      if (r.ok) {
        onServer = true;
        const now = read(key);
        if (now && now.at === at) write(key, { ...now, sv: at });
      } else if (r.status === 409) {
        onServer = true;
        offer(fromServer(await r.json() as ServerDraft));
      }
    }).catch(() => { /* offline: localStorage has it; the next open pushes it */ });
  };
  const remove = (keepalive = false) => {
    onServer = false;
    void fetch(url, { method: 'DELETE', keepalive }).catch(() => { /* next open drops or pushes */ });
  };
  // No `isConnected` guard: a form closed (Esc, other thread) within 2 s still sends its last edit.
  const sync = debounce(() => push(), 2000);

  /** A newer copy from another device: show it unless the user is typing here. */
  const offer = (srv: Draft) => {
    if (typed) return;
    const mine = read(key);
    fill(srv);
    write(key, srv);
    form.querySelector('.draft-note')?.remove();
    note(form, key, () => remove(), 'Draft from another device · ', mine && mine.body !== srv.body ? () => {
      const d = { ...mine, at: Date.now(), sv: undefined };
      fill(d); write(key, d); push();
    } : undefined);
  };

  void fetch(url, { headers: { accept: 'application/json' } }).then(async (r) => {
    // 204 / 404 = no draft (v23 C6: the server answers 204).
    if (!form.isConnected || (!r.ok && r.status !== 404)) return;
    const srv = r.status === 200 ? await r.json() as ServerDraft : null;
    if (srv) onServer = true;
    switch (reconcile(read(key), srv, typed)) {
      case 'take': if (srv) offer(fromServer(srv)); break;
      case 'push': push(); break;
      case 'drop':
        write(key, null);
        fill(blank);
        form.querySelector('.draft-note')?.remove();
        break;
      case 'keep': break;
    }
  }).catch(() => { /* offline: keep the local copy */ });

  let timer = 0;
  const persist = () => {
    const d = snap();
    write(key, worthSaving({ ...d, body: own(d.body) }, { body: '', subject: initSubject }) ? d : null);
  };
  const save = () => {
    dirty = true;
    clearTimeout(timer);
    timer = window.setTimeout(() => {
      persist();
      sync.call();
    }, 400);
  };
  const user = (e: Event) => { if (e.isTrusted) typed = true; save(); };
  form.addEventListener('input', user);
  form.addEventListener('change', user);
  form.addEventListener('htmx:afterRequest', (e) => {
    const d = (e as CustomEvent<{ successful?: boolean; elt?: Element }>).detail;
    if (d?.successful && d.elt === form) {
      clearTimeout(timer); sync.cancel(); dirty = false; write(key, null); remove();
    }
  });
  // An undone send gives this form back (sent.ts fires `draft-restored` on it): keep it as a draft
  // again. On the form, not on window: one window listener per open used to pile up (v23 C4).
  form.addEventListener('draft-restored', () => { typed = true; save(); });
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState !== 'hidden' || !form.isConnected) return;
    if (!dirty) return;
    clearTimeout(timer); sync.cancel(); persist(); push(true);
  });
}

/** "Draft restored · Discard" above the footer; Discard empties the form and forgets the draft. */
function note(form: HTMLFormElement, key: string, gone: () => void, text = 'Draft restored · ', mine?: () => void): void {
  const foot = form.querySelector('.sheet-foot');
  if (!foot) return;
  const p = document.createElement('p');
  p.className = 'draft-note muted small';
  p.setAttribute('role', 'status');
  p.textContent = text;
  if (mine) {
    const m = document.createElement('button');
    m.type = 'button';
    m.className = 'btn btn-ghost btn-sm';
    m.dataset.useMine = '';
    m.textContent = 'Use mine';
    m.addEventListener('click', () => { mine(); p.remove(); });
    p.append(m, ' ');
  }
  const b = document.createElement('button');
  b.type = 'button';
  b.className = 'btn btn-ghost btn-sm';
  b.dataset.discardDraft = '';
  b.textContent = 'Discard';
  b.addEventListener('click', () => {
    write(key, null);
    gone();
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
