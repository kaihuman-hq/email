// Draft autosave (v15): compose / reply / forward forms keep what was typed in localStorage
// (per browser), restore it on reopen and drop it once the message is sent.
// v22 WP-C: the server keeps a copy too (`/drafts/{key}`), so a draft follows to other devices.
// localStorage stays the first write (offline safe); the server write is debounced (2 s) and
// flushed with `keepalive` when the page is hidden. Merge rule: `reconcile` in draft-core.ts.
// fix WP-2: writes carry the server `rev` they are based on (409 = another device wrote: "Draft
// changed on another device · Use theirs / Keep mine"); uploaded files and From are part of the
// draft (`draft-atts` event to islands/attachments.ts, which reports back via `atts.dataset.meta`).
import type { Att } from '../attach-core';
import { queueLater } from '../net';
import { type Draft, type ServerDraft, debounce, draftKey, draftMode, sameDraft, fresh, fromServer, reconcile, serverKey, toServer, worthSaving } from '../draft-core';
import { span } from './signature';
import { NEW_VALUE } from '../project-core';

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
  const key = draftKey(val('thread'), val('resend'), val('draft'));
  const field = (n: string) => form.querySelector<HTMLInputElement | HTMLTextAreaElement>(`[name=${n}]`);
  const initSubject = field('subject')?.value ?? '';
  const from = () => form.querySelector<HTMLSelectElement>('select[name=from]');
  const atts = (): Att[] => {
    try { return JSON.parse(form.querySelector<HTMLInputElement>('input[name=atts]')?.dataset.meta ?? '[]') as Att[]; } catch { return []; }
  };
  const snap = (): Draft => {
    const d: Draft = {
      to: field('to')?.value ?? '', cc: field('cc')?.value ?? '', bcc: field('bcc')?.value ?? '',
      subject: field('subject')?.value ?? '', body: field('body')?.value ?? '',
      mode: form.querySelector<HTMLInputElement>('input[name=mode]:checked')?.value ?? '', at: Date.now(),
    };
    const a = atts();
    if (a.length) d.atts = a;
    const f = from()?.value;
    if (f) d.from = f;
    if (form.querySelector<HTMLInputElement>('input[name=separate]')?.checked) d.separate = true;
    const proj = form.querySelector<HTMLSelectElement>('select[name=project]')?.value;
    if (proj && proj !== NEW_VALUE) d.project = proj;
    if (rev !== undefined) d.rev = rev;
    return d;
  };

  const opened = form.querySelector<HTMLInputElement>('input[name=mode]:checked')?.value ?? '';
  const fill = (d: Draft) => {
    // An explicit Reply all / Forward wins over the draft's mode; then only the text comes back.
    const m = draftMode(opened, d.mode);
    if (m !== opened) {
      const r = form.querySelector<HTMLInputElement>(`input[name=mode][value="${CSS.escape(m)}"]`);
      if (r) r.checked = true;
    }
    for (const n of m === d.mode ? FIELDS : (['body'] as const)) { const f = field(n); if (f) f.value = d[n]; }
    const sel = from();
    if (sel && d.from && d.from !== sel.value && [...sel.options].some((o) => o.value === d.from)) {
      sel.value = d.from;
      sel.dispatchEvent(new Event('change', { bubbles: true })); // hint, signature, size limit
    }
    const ps = form.querySelector<HTMLSelectElement>('select[name=project]');
    if (ps && d.project && [...ps.options].some((o) => o.value === d.project)) ps.value = d.project;
    const sep = form.querySelector<HTMLInputElement>('input[name=separate]');
    if (sep) sep.checked = !!d.separate;
    form.dataset.draftAtts = JSON.stringify(d.atts ?? []);
    form.dispatchEvent(new CustomEvent('draft-atts', { detail: d.atts ?? [] }));
  };
  let rev: number | undefined; // server revision the next write is based on
  const blank = snap();
  const sk = serverKey(key);
  const url = '/drafts/' + encodeURIComponent(sk);
  let typed = false;
  let dirty = false; // a user edit not yet sent to the server
  let pending = false; // an edit typed here since the last server sync (before the 400 ms save too)
  let onServer = false;

  const saved = read(key);
  const local = fresh(saved, Date.now()) ? saved : null;
  rev = local?.rev;
  if (local) { fill(local); note(form, key, () => remove()); } else if (saved) write(key, null);

  /** Server write of what localStorage holds now (or a delete when nothing is worth keeping). */
  const push = (keepalive = false) => {
    dirty = false;
    pending = false;
    const d = read(key);
    if (!d) { if (onServer) remove(keepalive); return; }
    const at = d.at;
    const body = toServer({ ...d, rev: rev ?? 0 });
    void fetch(url, {
      method: 'PUT', keepalive, headers: { 'content-type': 'application/json' }, body: JSON.stringify(body),
    }).then(async (r) => {
      if (r.ok) {
        onServer = true;
        const j = await r.json().catch(() => ({})) as { rev?: number };
        if (typeof j.rev === 'number') rev = j.rev;
        const now = read(key);
        if (now && now.at === at) write(key, { ...now, sv: at, ...(rev !== undefined ? { rev } : {}) });
      } else if (r.status === 409) {
        onServer = true;
        const srv = fromServer(await r.json() as ServerDraft);
        const mine = read(key);
        if (mine && mine.body === srv.body) { rev = srv.rev; write(key, { ...mine, rev, sv: mine.at }); push(); return; }
        conflict(srv);
      }
    }).catch(() => { /* offline: localStorage has it; the next open pushes it */ });
  };
  const remove = (keepalive = false) => {
    onServer = false;
    rev = undefined;
    // Offline: the delete waits in the device queue (net.ts), else the next open drops or pushes.
    void fetch(url, { method: 'DELETE', keepalive }).catch(() => void queueLater('DELETE', url));
  };
  // No `isConnected` guard: a form closed (Esc, other thread) within 2 s still sends its last edit.
  const sync = debounce(() => push(), 2000);

  /** Both devices changed the draft: the user picks. Until then nothing is written. */
  const conflict = (srv: Draft) => {
    sync.cancel();
    form.querySelector('.draft-note')?.remove();
    choose(form, () => {
      rev = srv.rev;
      fill(srv);
      write(key, srv);
    }, () => {
      rev = srv.rev;
      const d = { ...snap(), at: Date.now() };
      write(key, d);
      push();
    });
  };
  /** A newer copy from another device: show it unless the user is typing here. */
  const offer = (srv: Draft) => {
    if (typed) return conflict(srv);
    const mine = read(key);
    rev = srv.rev;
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
      case 'conflict': if (srv) conflict(fromServer(srv)); break;
      case 'push': if (srv && srv.rev !== undefined) rev = srv.rev; push(); break;
      case 'drop':
        write(key, null);
        fill(blank);
        form.querySelector('.draft-note')?.remove();
        break;
      case 'keep': if (srv && srv.rev !== undefined && rev === undefined) rev = srv.rev; break;
    }
  }).catch(() => { /* offline: keep the local copy */ });

  let timer = 0;
  /** Writes localStorage; false when nothing changed (the stored copy keeps its clock). */
  const persist = (): boolean => {
    const d = snap();
    const prev = read(key);
    if (prev && sameDraft(prev, d)) return false;
    write(key, worthSaving({ ...d, body: own(d.body) }, { body: '', subject: initSubject }) ? d : null);
    return true;
  };
  const save = () => {
    clearTimeout(timer);
    timer = window.setTimeout(() => {
      if (!persist()) return;
      dirty = true;
      sync.call();
    }, 400);
  };
  const user = (e: Event) => { if (e.isTrusted) { typed = true; pending = true; } save(); };
  // fix3: the Gmail copy of this draft was imported / dropped (SSE `draft-changed` -> window event);
  // the reaction lives in drafts-remote.ts (loaded on demand).
  const onRemote = (e: Event) => {
    if (!form.isConnected) { window.removeEventListener('draft-changed', onRemote); return; }
    const ev = (e as CustomEvent<{ key: string; kind: 'imported' | 'dropped' }>).detail;
    if (ev.key !== sk) return;
    void import('./drafts-remote').then((m) => m.remote({
      form, ev, url, unsaved: () => pending || dirty,
      cancel: () => sync.cancel(), fill, snap, read: () => read(key), write: (d) => write(key, d), push: () => push(),
      state: (r, srv) => { rev = r; if (srv) { pending = dirty = false; onServer = true; } },
      gone: () => { onServer = false; rev = undefined; pending = dirty = false; },
    }));
  };
  window.addEventListener('draft-changed', onRemote);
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
    clearTimeout(timer);
    if (persist()) dirty = true;
    if (!dirty) return;
    sync.cancel(); push(true);
  });
}

/** "Draft changed on another device · Use theirs / Keep mine" above the footer (fix WP-2). */
function choose(form: HTMLFormElement, theirs: () => void, mine: () => void): void {
  const p = document.createElement('p');
  p.className = 'draft-note muted small';
  p.setAttribute('role', 'status');
  p.dataset.draftConflict = '';
  p.textContent = 'Draft changed on another device · ';
  const btn = (text: string, data: string, fn: () => void) => {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'btn btn-ghost btn-sm';
    b.dataset[data] = '';
    b.textContent = text;
    b.addEventListener('click', () => { fn(); p.remove(); });
    return b;
  };
  p.append(btn('Use theirs', 'useTheirs', theirs), ' ', btn('Keep mine', 'keepMine', mine));
  place(form, p);
}

/** "Draft restored · Discard" above the footer; Discard empties the form and forgets the draft. */
function note(form: HTMLFormElement, key: string, gone: () => void, text = 'Draft restored · ', mine?: () => void): void {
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
  place(form, p);
}

/** Draft notes go into the foot's status line (compose WP-2, before the key hints), else above
 * the footer (old markup). */
function place(form: HTMLFormElement, p: HTMLElement): void {
  const s = form.querySelector('.cx-status');
  if (s) s.insertBefore(p, s.querySelector(':scope > .cx-keys'));
  else form.querySelector('.sheet-foot')?.before(p);
}
