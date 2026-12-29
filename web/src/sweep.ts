// Sweep view (`/sweep`, zero plan F1, WP-D): open mail as batches, one key per batch.
// Chunk (loaded by `late.ts`). Markup: server/src/web/sweep_templates.rs. Pure parts: sweep-core.ts.
import htmx from 'htmx.org';
import { toast, runUndo } from './toast';
import { KEYMAP, displayKeys, remap } from './keymap';
import { keyHint } from './help';
import { translateKey } from './keymap-core';
import { type Act, type Action, actBody, doneText, headText, keyAction, nextFocus, sweepHints } from './sweep-core';

const page = (): HTMLElement | null => document.querySelector<HTMLElement>('#list #sweep');
const batches = (): HTMLElement[] => [...document.querySelectorAll<HTMLElement>('#sweep-batches > li.sweep-batch:not(.leaving)')];
let idx = 0;

function parseAct(s: string | undefined): Act {
  try { return s ? (JSON.parse(s) as Act) : { action: 'done' }; } catch { return { action: 'done' }; }
}

function paint(scroll = true): void {
  const bs = batches();
  if (!bs.length) return;
  idx = Math.max(0, Math.min(idx, bs.length - 1));
  for (const [i, b] of bs.entries()) {
    const on = i === idx;
    b.classList.toggle('cursor', on);
    b.setAttribute('aria-selected', on ? 'true' : 'false');
  }
  const list = document.getElementById('sweep-batches');
  list?.setAttribute('aria-activedescendant', bs[idx]!.id);
  if (scroll) bs[idx]!.scrollIntoView({ block: 'nearest' });
}

function updateHead(): void {
  const bs = batches();
  const sum = document.querySelector<HTMLElement>('#sweep .sweep-sum');
  if (!sum) return;
  const mails = bs.reduce((n, b) => n + Number(b.dataset.count ?? 0), 0);
  sum.textContent = headText(bs.length, mails, bs.length * 15);
}

function showEnd(): void {
  const p = page();
  const tpl = document.getElementById('sweep-end-tpl') as HTMLTemplateElement | null;
  if (!p || !tpl || p.querySelector('.sweep-end')) return;
  p.querySelector('#sweep-batches')?.replaceWith(tpl.content.cloneNode(true));
  p.querySelector<HTMLElement>('.sweep-end')?.focus();
}

async function post<T>(url: string, body: Record<string, string>): Promise<T> {
  const r = await fetch(url, { method: 'POST', headers: { 'HX-Request': 'true', Accept: 'application/json' }, body: new URLSearchParams(body) });
  if (!r.ok) throw new Error(String(r.status));
  return (await r.json()) as T;
}

interface ActResult { ok: boolean; done: number[]; rule_id?: number; unsub_failed?: boolean; undo?: unknown; suggest?: unknown }

function reload(): void {
  void htmx.ajax('get', '/sweep', '#list').catch(() => undefined);
}

/** Batches acted on in this tab: a list refresh that started before the act committed (SSE,
 * cached paint) must not bring them back, or the next Enter acts on them twice. */
const acted = new Map<string, number>();
const ACTED_MS = 30_000;
function dropActed(): void {
  const now = Date.now();
  for (const [id, at] of acted) if (now - at > ACTED_MS) acted.delete(id);
  document.querySelectorAll<HTMLElement>('#sweep-batches > li.sweep-batch').forEach((li) => { if (acted.has(li.dataset.batch ?? '')) li.remove(); });
  if (!page()) return;
  if (!batches().length) showEnd(); else updateHead();
}

function undo(res: ActResult, title: string, id: string): void {
  acted.delete(id);
  void post('/sweep/undo', { undo: JSON.stringify(res.undo ?? null), rule_id: res.rule_id != null ? String(res.rule_id) : '' })
    .then(() => { toast(`${title}: undone`); htmx.trigger(document.body, 'mail-changed'); reload(); },
      () => toast('That could not be undone.'));
}

/** Act on batch `b`; `action` = a key's action or `suggest`. */
async function act(b: HTMLElement, action: Action | 'suggest', extra?: Act): Promise<void> {
  const suggest = parseAct(b.dataset.suggest);
  const ruleBox = b.querySelector<HTMLInputElement>('input.sb-rule-on');
  const rule = !!ruleBox?.checked && (action === 'suggest' || (extra?.action ?? action) === suggest.action);
  const ids = (b.dataset.ids ?? '').split(',').filter(Boolean).map(Number);
  const body = actBody({ id: b.dataset.batch!, ids, suggest }, extra ? 'suggest' : action, rule);
  if (extra) { body.action = String(extra.action); delete body.to; delete body.days; if (extra.to) body.to = extra.to; if (extra.days != null) body.days = String(extra.days); }
  const shown: Act = { action: body.action!, to: body.to, days: body.days ? Number(body.days) : undefined };
  const title = b.dataset.title ?? 'Batch';
  const all = batches().map((x) => x.dataset.batch!);
  const next = nextFocus(all, b.dataset.batch!);
  b.classList.add('leaving');
  acted.set(b.dataset.batch!, Date.now());
  idx = next < 0 ? 0 : next;
  if (next < 0) showEnd(); else { paint(); updateHead(); }
  let res: ActResult;
  try { res = await post<ActResult>('/sweep/act', body); }
  catch { acted.delete(b.dataset.batch!); toast('That change could not be saved.'); reload(); return; }
  if (res.unsub_failed) { acted.delete(b.dataset.batch!); toast('Unsubscribe failed, nothing deleted'); reload(); return; }
  window.setTimeout(() => { b.remove(); dropActed(); }, 260);
  htmx.trigger(document.body, 'mail-changed');
  const n = shown.action === 'keep' ? ids.length : res.done.length;
  const msg = doneText(title, n, shown) + (res.rule_id != null ? ' · rule saved' : '');
  toast(msg, shown.action === 'keep' && res.undo == null ? undefined : () => undo(res, title, b.dataset.batch!));
  if (res.suggest) htmx.trigger(document.body, 'suggest', res.suggest);
}

function toggleRule(b: HTMLElement | undefined): void {
  const box = b?.querySelector<HTMLInputElement>('input.sb-rule-on');
  if (box) box.checked = !box.checked;
}

function expand(b: HTMLElement | undefined): void {
  if (!b) return;
  const open = !b.classList.contains('open');
  b.classList.toggle('open', open);
  b.querySelector('.sb-more')?.setAttribute('aria-expanded', String(open));
}

let gAt = 0;

function typing(t: EventTarget | null): boolean {
  const el = t as HTMLElement | null;
  return !!el && (el.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(el.tagName) && !(el as HTMLInputElement).classList?.contains('sb-rule-on'));
}

function onKey(e: KeyboardEvent): void {
  if (!page() || e.metaKey || e.ctrlKey || e.altKey || e.isComposing) return;
  if (document.querySelector('dialog[open], .palette-backdrop:not([hidden]), #pane > *')) return;
  if (typing(e.target)) return;
  if ((e.target as Element | null)?.closest?.('button, a[href], summary') && (e.key === 'Enter' || e.key === ' ')) return;
  if (e.key === 'g') { gAt = Date.now(); return; }
  if (Date.now() - gAt < 1500) { gAt = 0; return; }
  const t = e.key.length === 1 ? translateKey(e.key, remap(), KEYMAP, 'sweep') : e.key;
  if (t === 'dead') { e.preventDefault(); e.stopImmediatePropagation(); return; }
  const a = keyAction(t);
  if (!a) return;
  const bs = batches();
  const cur = bs[idx];
  if (a.kind !== 'undo' && !cur) return;
  e.preventDefault();
  e.stopImmediatePropagation();
  switch (a.kind) {
    case 'move': idx += a.delta; paint(); break;
    case 'rule': toggleRule(cur); break;
    case 'expand': expand(cur); break;
    case 'undo': runUndo(); break;
    case 'act': void act(cur!, a.action); break;
  }
}

function onClick(e: MouseEvent): void {
  const el = e.target as Element;
  const b = el.closest<HTMLElement>('#sweep-batches > li.sweep-batch');
  if (!b) return;
  idx = batches().indexOf(b);
  const btn = el.closest<HTMLElement>('[data-sweep-act]');
  if (btn) {
    e.preventDefault();
    paint(false);
    const kind = btn.dataset.sweepAct!;
    if (kind === 'suggest') void act(b, 'suggest');
    else void act(b, kind as Action, { action: kind, to: btn.dataset.to, days: btn.dataset.days ? Number(btn.dataset.days) : undefined });
    return;
  }
  if (el.closest('.sb-more')) { e.preventDefault(); expand(b); return; }
  if (!el.closest('a, input, label')) paint(false);
}

/** Hint bar: the Sweep keys while `#list #sweep` is shown (list hints hidden by CSS), else as before. */
function syncHints(): void {
  const bar = document.getElementById('hints');
  if (!bar) return;
  const on = !!page();
  bar.classList.toggle('sweep-mode', on);
  bar.querySelector('.hint-sweep')?.remove();
  if (!on) return;
  const map = remap();
  const html = sweepHints(KEYMAP, (r) => displayKeys(r, map, KEYMAP)).map((h) => keyHint(h.keys, h.label)).join('');
  bar.insertAdjacentHTML('afterbegin', `<span class="hint-sweep">${html}</span>`);
}

export function initSweep(): void {
  document.addEventListener('keydown', onKey, true);
  document.addEventListener('click', onClick);
  const start = () => { syncHints(); if (page()) { dropActed(); idx = 0; paint(false); document.getElementById('sweep-batches')?.focus({ preventScroll: true }); } };
  document.body.addEventListener('htmx:afterSwap', (e) => {
    if ((e as CustomEvent).detail?.target?.id === 'list') start();
  });
  // Cached paints (list-cache) replace #list without an htmx swap: follow its children too.
  const list = document.getElementById('list');
  if (list) new MutationObserver(() => { if (page() && acted.size) dropActed(); if (!!page() !== document.getElementById('hints')?.classList.contains('sweep-mode')) syncHints(); }).observe(list, { childList: true });
  start();
}
