// Settings (v20 WP-E). The server copy (`GET /prefs.json`, `POST /settings`) is the truth; every
// pref is mirrored to localStorage `pref:<name>` so readers stay synchronous (theme-init.js reads
// `pref:zoom` before first paint; WP-C reads `pref:advance` and `pref:keys`).
import { afterFirstList } from './after-paint';
import { busy, track } from './progress';
export const NAMES = ['advance', 'zoom', 'start', 'keys', 'preview', 'theme', 'after_send'] as const;
type Name = (typeof NAMES)[number];
type Prefs = Record<Name, string> & { keymap?: Record<string, string> };

const html = document.documentElement;
const read = (k: string): string | null => { try { return localStorage.getItem(k); } catch { return null; } };
const write = (k: string, v: string | null): void => {
  try { if (v === null) localStorage.removeItem(k); else localStorage.setItem(k, v); } catch { /* private mode */ }
};

export const pref = (n: Name): string | null => read(`pref:${n}`);

/** Put one pref into effect in this page (and in the keys other modules already read). */
export function apply(n: Name, v: string): void {
  write(`pref:${n}`, v);
  if (n === 'zoom') {
    if (v === 'auto') html.removeAttribute('data-zoom'); else html.setAttribute('data-zoom', v);
  } else if (n === 'keys') {
    html.setAttribute('data-keys', v);
  } else if (n === 'theme') {
    write('theme', v === 'auto' ? null : v);
    html.setAttribute('data-theme', v === 'auto' ? (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light') : v);
  } else if (n === 'preview') {
    write('preview', v === 'on' ? '1' : '0');
    document.getElementById('app')?.classList.toggle('preview-on', v === 'on');
    document.querySelector('[data-preview-toggle]')?.setAttribute('aria-pressed', String(v === 'on'));
  }
}

function post(body: Partial<Prefs> | { keymap: Record<string, string> }): Promise<Prefs | null> {
  return track(fetch('/settings', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) }))
    .then((r) => (r.ok ? (r.json() as Promise<Prefs>) : null), () => null);
}

/** Server copy wins; first run in a browser hands its old local choices to the server once. */
async function boot(): Promise<void> {
  const res = await fetch('/prefs.json').catch(() => null);
  if (!res || !res.ok) return;
  let p = (await res.json()) as Prefs;
  if (!read('pref:migrated')) {
    const legacy: Partial<Prefs> = {};
    const th = read('theme');
    if ((th === 'light' || th === 'dark') && p.theme === 'auto') legacy.theme = th;
    if (read('preview') === '1' && p.preview === 'off') legacy.preview = 'on';
    if (read('overview-first') === '1' && p.start === 'needs-answer') legacy.start = 'overview';
    if (Object.keys(legacy).length) p = (await post(legacy)) ?? p;
    write('pref:migrated', '1');
  }
  write('pref:keymap', p.keymap && Object.keys(p.keymap).length ? JSON.stringify(p.keymap) : null);
  for (const n of NAMES) if (typeof p[n] === 'string' && (n !== 'preview' || pref('preview') !== p.preview)) apply(n, p[n]);
}

/** `start` as an address-bar hash, set before main.ts reads it (only when the URL names no view). */
function applyStart(): void {
  const s = pref('start');
  if (location.hash || !s || s === 'needs-answer') return;
  history.replaceState(null, '', `#${s}`);
}

/** Settings "Keyboard": Save sends the whole `keymap` object; the server's error text is shown, nothing changes then. */
function bindKeymap(): void {
  document.addEventListener('click', (e) => {
    const btn = (e.target as Element).closest<HTMLElement>('[data-keymap-save], [data-keymap-reset]');
    const form = btn?.closest<HTMLElement>('[data-keymap]');
    if (!btn || !form) return;
    e.preventDefault();
    const map: Record<string, string> = {};
    if (btn.hasAttribute('data-keymap-save')) {
      form.querySelectorAll<HTMLInputElement>('input[data-key-id]').forEach((i) => {
        if (i.value && i.value !== i.dataset.default) map[i.dataset.keyId!] = i.value;
      });
    }
    const msg = form.querySelector<HTMLElement>('[data-keymap-msg]');
    const done = busy(btn);
    if (msg) msg.textContent = '';
    void track(fetch('/settings', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ keymap: map }) }))
      .finally(done)
      .then(async (r) => {
        if (!r.ok) { if (msg) msg.textContent = (await r.text()).replace(/<[^>]+>/g, '') || 'Not saved'; return; }
        write('pref:keymap', Object.keys(map).length ? JSON.stringify(map) : null);
        if (btn.hasAttribute('data-keymap-reset')) form.querySelectorAll<HTMLInputElement>('input[data-key-id]').forEach((i) => { i.value = i.dataset.default ?? ''; });
        if (msg) msg.textContent = 'Saved';
      }, () => { if (msg) msg.textContent = 'Not saved (offline)'; });
  });
}

function bindPage(): void {
  document.addEventListener('change', (e) => {
    const sel = (e.target as Element).closest<HTMLSelectElement>('select[data-pref]');
    if (!sel) return;
    const n = sel.dataset.pref as Name;
    apply(n, sel.value); // at once, no reload
    const row = sel.closest('.set-row');
    row?.classList.remove('saved', 'failed');
    row?.setAttribute('aria-busy', 'true');
    // The daily Sweep reminder (zero plan F7) runs at a local time: the server needs the offset.
    const extra = n === ('sweep_at' as string) ? { tzo: new Date().getTimezoneOffset() } : {};
    void post({ [n]: sel.value, ...extra } as Partial<Prefs>).then((p) => {
      row?.removeAttribute('aria-busy');
      sel.closest('.set-row')?.classList.toggle('saved', !!p);
      if (!p) sel.closest('.set-row')?.classList.add('failed');
    });
  });
}

/** Single-letter shortcuts off: mod-key ones, Esc and typing stay. Capture, so it runs before every key listener. */
function bindKeys(): void {
  document.addEventListener('keydown', (e) => {
    // Only single characters: Enter, arrows, Tab, Delete keep working (like `islands/keys.ts`).
    if (html.getAttribute('data-keys') !== 'off' || e.metaKey || e.ctrlKey || e.key.length !== 1) return;
    const t = e.target as HTMLElement | null;
    if (t && (/^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName) || t.isContentEditable)) return;
    if (document.querySelector('dialog[open], .palette-backdrop:not([hidden])')) return;
    e.stopImmediatePropagation();
  }, true);
}

/** The theme and preview buttons keep their own local choice; send it to the server. */
function followToggles(): void {
  document.addEventListener('click', (e) => {
    const el = e.target as Element;
    if (el.closest('[data-theme-toggle]')) {
      setTimeout(() => { const t = html.getAttribute('data-theme'); if (t) { write('pref:theme', t); void post({ theme: t }); } });
    } else if (el.closest('[data-preview-toggle]')) {
      setTimeout(() => { const v = document.getElementById('app')?.classList.contains('preview-on') ? 'on' : 'off'; write('pref:preview', v); void post({ preview: v }); });
    }
  });
}

export function initSettings(): void {
  const k = pref('keys'); if (k) html.setAttribute('data-keys', k);
  applyStart();
  bindKeys();
  bindPage();
  bindKeymap();
  followToggles();
  afterFirstList(() => void boot());
}
