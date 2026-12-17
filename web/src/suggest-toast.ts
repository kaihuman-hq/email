// Rule suggestion line (zero plan F2, WP-D): an action that crossed a learning bar answers with
// `HX-Trigger: {"suggest": {...}}` (htmx fires `suggest` on the body; `actions.ts::send` does the
// same for its fetch POSTs, sweep.ts for its own). Shown above the toast: "Always delete from
// Stripe? · Yes · 7 days · Not now". Chunk, loaded by `late.ts`. Pure text: suggest-core.ts.
import htmx from 'htmx.org';
import { toast } from './toast';
import { type Suggest, type SuggestAct, acceptBody, actLabel, canShow } from './suggest-core';

let shownToday: number[] = [];

async function post<T>(url: string, body: Record<string, string>): Promise<T> {
  const r = await fetch(url, { method: 'POST', headers: { 'HX-Request': 'true', Accept: 'application/json' }, body: new URLSearchParams(body) });
  if (!r.ok) throw new Error(String(r.status));
  return (await r.json()) as T;
}

function root(): HTMLElement {
  let r = document.getElementById('suggest-root');
  if (!r) {
    r = document.createElement('div');
    r.id = 'suggest-root';
    document.body.append(r);
  }
  return r;
}

function close(el: HTMLElement): void { el.remove(); }

export function showSuggest(s: Suggest): void {
  const now = Date.now();
  shownToday = shownToday.filter((t) => now - t < 86_400_000);
  if (!canShow(s, shownToday.length)) return;
  shownToday.push(now);
  const el = document.createElement('div');
  el.className = 'suggest-toast';
  el.setAttribute('role', 'status');
  el.dataset.key = s.key;
  const text = document.createElement('span');
  text.className = 'suggest-text';
  text.textContent = s.text;
  el.append(text);
  const btn = (label: string, cls: string, fn: () => void): void => {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = cls;
    b.textContent = label;
    b.addEventListener('click', fn);
    el.append(b);
  };
  s.actions.forEach((a: SuggestAct, i: number) => {
    btn(i === 0 ? 'Yes' : actLabel(a), i === 0 ? 'btn btn-sm sg-yes' : 'btn btn-sm btn-ghost', () => {
      close(el);
      void post<{ rule_id: number; applied: number }>('/suggestions/accept', acceptBody(s.key, a, true))
        .then((r) => toast(r.applied ? `Rule saved · applied to ${r.applied}` : 'Rule saved'), () => toast('The rule could not be saved.'));
    });
  });
  btn('Not now', 'btn btn-sm btn-ghost sg-no', () => {
    close(el);
    void post('/suggestions/dismiss', { key: s.key }).catch(() => undefined);
  });
  root().replaceChildren(el);
  window.setTimeout(() => close(el), 15_000);
}

/** Rules page head list (`GET /suggestions`): accept / dismiss buttons. */
function onListClick(e: MouseEvent): void {
  const btn = (e.target as Element).closest<HTMLElement>('.suggest-item [data-sg-accept], .suggest-item [data-sg-dismiss]');
  const li = btn?.closest<HTMLElement>('.suggest-item');
  const key = li?.dataset.key;
  if (!btn || !li || !key) return;
  e.preventDefault();
  li.remove();
  if (btn.dataset.sgAccept) {
    const a: SuggestAct = { id: btn.dataset.sgAccept, days: btn.dataset.days ? Number(btn.dataset.days) : undefined, to: btn.dataset.to };
    void post<{ rule_id: number; applied: number }>('/suggestions/accept', acceptBody(key, a, true))
      .then((r) => { toast(r.applied ? `Rule saved · applied to ${r.applied}` : 'Rule saved'); void htmx.ajax('get', '/smart-rules', '#pane').catch(() => undefined); },
        () => toast('The rule could not be saved.'));
  } else void post('/suggestions/dismiss', { key }).catch(() => undefined);
}

export function initSuggest(): void {
  document.addEventListener('click', onListClick);
  document.body.addEventListener('suggest', (e) => {
    const d = (e as CustomEvent).detail as Partial<Suggest> & { value?: Suggest } | null;
    const s = d?.key ? (d as Suggest) : d?.value;
    if (s?.key) showSuggest(s);
  });
}
