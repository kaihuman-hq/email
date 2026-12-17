// Passkey buttons (own entry `assets/auth.js`, loaded only by /login, /security and
// /auth/enrol; CSP `script-src 'self'`, so no inline code). Buttons:
//   [data-auth=register]  add a passkey (name from [data-auth-name], if any), then reload
//   [data-auth=login]     passkey login; next = "/" -> go there, "password" -> show
//                         [data-auth-password] (or go to /login?step=password)
//   [data-auth=stepup]    renew the step-up window, then reload
// Errors go to the nearest [data-auth-msg].
// /security pairing card: [data-expires=<unix>] counts down mm:ss (the server text "Valid
// until … UTC" stays without JS); at 0 the card gets `.expired`. [data-copy] copies its value.
import { assertionJson, attestationJson, creationOptions, mmss, remaining, requestOptions } from './auth-core';

type Json = Record<string, unknown>;
type Cred = Parameters<typeof assertionJson>[0];

async function post(url: string, body: Json = {}): Promise<Json> {
  const res = await fetch(url, {
    method: 'POST',
    credentials: 'same-origin',
    headers: { 'content-type': 'application/json', accept: 'application/json' },
    body: JSON.stringify(body),
  });
  let data: Json = {};
  try { data = (await res.json()) as Json; } catch { /* non-JSON (redirect to /login etc.) */ }
  if (!res.ok) throw new Error(typeof data.error === 'string' ? data.error : `Request failed (${res.status})`);
  return data;
}

function msgFor(btn: Element): HTMLElement | null {
  return btn.closest('form, section, main')?.querySelector<HTMLElement>('[data-auth-msg]')
    ?? document.querySelector<HTMLElement>('[data-auth-msg]');
}

function say(btn: Element, text: string) {
  const m = msgFor(btn);
  if (m) {
    m.textContent = text;
    m.hidden = !text;
  }
}

function friendly(e: unknown): string {
  if (e instanceof DOMException) {
    if (e.name === 'NotAllowedError') return 'Cancelled or timed out';
    if (e.name === 'InvalidStateError') return 'This passkey is already registered';
    if (e.name === 'SecurityError') return 'Passkeys need https on this address';
  }
  return e instanceof Error ? e.message : 'Something went wrong';
}

async function register(btn: HTMLElement) {
  const opts = await post('/auth/passkey/register/start');
  const cred = (await navigator.credentials.create({ publicKey: creationOptions(opts) })) as PublicKeyCredential | null;
  if (!cred) throw new Error('No passkey created');
  const name = (btn.closest('form, section, main') ?? document).querySelector<HTMLInputElement>('[data-auth-name]')?.value;
  await post('/auth/passkey/register/finish', attestationJson(cred as unknown as Cred, name || undefined));
  location.reload();
}

async function assertion(start: string, finish: string): Promise<Json> {
  const opts = await post(start);
  const cred = (await navigator.credentials.get({ publicKey: requestOptions(opts) })) as PublicKeyCredential | null;
  if (!cred) throw new Error('No passkey chosen');
  return post(finish, assertionJson(cred as unknown as Cred));
}

async function login() {
  const r = await assertion('/auth/passkey/login/start', '/auth/passkey/login/finish');
  if (r.next === 'password') {
    const box = document.querySelector<HTMLElement>('[data-auth-password]');
    if (!box) {
      location.assign('/login?step=password');
      return;
    }
    box.hidden = false;
    box.querySelector<HTMLInputElement>('input[type=password]')?.focus();
    return;
  }
  const next = typeof r.next === 'string' && r.next.startsWith('/') && !r.next.startsWith('//') ? r.next : '/';
  location.assign(next);
}

async function stepup() {
  await assertion('/auth/stepup/start', '/auth/stepup/finish');
  location.reload();
}

const ACTIONS: Record<string, (b: HTMLElement) => Promise<void>> = { register, login: () => login(), stepup: () => stepup() };

document.addEventListener('click', (e) => {
  const btn = (e.target as Element).closest<HTMLElement>('[data-auth]');
  const run = btn && ACTIONS[btn.dataset.auth ?? ''];
  if (!btn || !run) return;
  e.preventDefault();
  if (!window.PublicKeyCredential) {
    say(btn, 'This browser does not support passkeys');
    return;
  }
  if (btn.getAttribute('aria-busy') === 'true') return;
  btn.setAttribute('aria-busy', 'true');
  say(btn, '');
  run(btn)
    .catch((err) => say(btn, friendly(err)))
    .finally(() => btn.removeAttribute('aria-busy'));
});

function tick() {
  const now = Date.now() / 1000;
  let live = false;
  for (const el of document.querySelectorAll<HTMLElement>('[data-expires]')) {
    const left = remaining(Number(el.dataset.expires), now);
    el.textContent = left > 0 ? `Valid for ${mmss(left)}` : 'Expired';
    el.closest('.sec-card')?.classList.toggle('expired', left === 0);
    if (left > 0) live = true;
  }
  if (live) setTimeout(tick, 1000 - (Date.now() % 1000));
}
tick();

document.addEventListener('click', (e) => {
  const btn = (e.target as Element).closest<HTMLElement>('[data-copy]');
  if (!btn || btn.closest('.codeblock')) return;
  e.preventDefault();
  const label = btn.textContent;
  navigator.clipboard?.writeText(btn.dataset.copy ?? '').then(
    () => { btn.textContent = 'Copied'; setTimeout(() => { btn.textContent = label; }, 1500); },
    () => { btn.textContent = 'Copy failed'; setTimeout(() => { btn.textContent = label; }, 1500); },
  );
});

// Copy buttons of the help page (`.codeblock [data-copy]`): own copy, so this entry stays free
// of app code. Copies the block's <pre> text.
document.addEventListener('click', (e) => {
  const btn = (e.target as Element).closest<HTMLElement>('.codeblock [data-copy]');
  const text = btn?.closest('.codeblock')?.querySelector('pre')?.textContent;
  if (!btn || text == null) return;
  const done = (ok: boolean) => {
    btn.textContent = ok ? 'Copied' : 'Select + copy';
    window.setTimeout(() => { btn.textContent = 'Copy'; }, 1500);
  };
  navigator.clipboard?.writeText(text).then(() => done(true), () => done(false)) ?? done(false);
});
