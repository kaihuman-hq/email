import htmx from 'htmx.org';
import { clearPicks, cursor, cursorToRestored, flushScroll, isHead, members, pickedCount, removeRows, setCursor, stackOf, targets, type Target } from '../list';
import { runUndo, toast } from '../toast';
import { threadIdOf, threads } from '../thread-cache.ts';
import { failedPost, own, queueFirst, queueLater, withRetry } from '../net.ts';
import { advanceTarget } from '../advance-core.ts';
import { composeUrl, replyPlace, replyScroll } from '../reply-slot-core.ts';
import { dropThread, listItems } from '../prefetch';
import { lists, shown } from '../list-cache.ts';
import { todoLink } from '../kaihuman-core.ts';
import { paneClosed } from '../nav-history';
import { syncTitle } from '../title';

const NAMES: Record<string, string> = {
  screener: 'Screener',
  'needs-answer': 'Needs answer',
  waiting: 'Waiting',
  feed: 'Feed',
  'paper-trail': 'Records',
  done: 'Done',
  todo: 'To do',
};
const app = () => document.getElementById('app');
const openArticle = () => document.querySelector<HTMLElement>('#pane:not([data-closing]) article[data-thrid]');

export interface Current { id: string; row: HTMLElement | null }

/** Current single thread: the open reader article, else the cursor row. */
export function currentThread(): Current | null {
  const art = openArticle();
  if (art?.dataset.thrid) return { id: art.dataset.thrid, row: null };
  const row = cursor();
  if (row?.dataset.thrid) return { id: row.dataset.thrid, row };
  return null;
}

// ── Auto-advance (v20 WP-C) ────────────────────────────────────────────────────────────────────
/** `localStorage` preference written by the settings page (WP-E); `null` when unset or blocked. */
export const pref = (name: string): string | null => {
  try { return localStorage.getItem(`pref:${name}`); } catch { return null; }
};
let armed = 0;
let armDir: string | null = null;
/** The next action that closes the reader (a reader key: e, w, #, h, m, t, ], [) opens the next row instead. */
export function armAdvance(dir?: 'next' | 'previous'): void { armed = Date.now(); armDir = dir ?? null; }
export const disarmAdvance = (): void => { armed = 0; };
const rowOf = (id: string) => document.querySelector<HTMLElement>(`#list .thread-row[data-thrid="${CSS.escape(id)}"]`);

/** Open the row after (or before) the open thread; false when there is none (last row, `list` pref). */
function advance(): boolean {
  const at = armed;
  armed = 0;
  const id = openArticle()?.dataset.thrid;
  if (!at || Date.now() - at > 60_000 || !id) return false;
  const next = advanceTarget(listItems(), id, armDir ?? pref('advance'));
  const row = next ? rowOf(next) : null;
  if (!next || !row) return false;
  setCursor(row);
  openRow(row);
  return true;
}

/** Thread the pane should show (late answers for others are dropped in `main.ts`); `undefined` until
 * the first open, `null` after the reader closed. */
let wanted: string | null | undefined;
export const wantedThread = (): string | null | undefined => wanted;
/** A thread load into the pane that `openThread` did not start (plain `hx-get` links, live refresh). */
export const wantThread = (id: string): void => { wanted = id; };

export function closeReader(): void {
  const a = app();
  if (!a?.classList.contains('has-pane')) return;
  if (advance()) return;
  wanted = null;
  a.classList.remove('has-pane');
  document.getElementById('list')?.removeAttribute('inert');
  const pane = document.getElementById('pane');
  // Empty the hidden pane after the list is painted: tearing down a thread and its mail frames took
  // most of Esc (native-feel P1). Nothing new may have opened meanwhile.
  const old = pane?.firstElementChild;
  if (pane && old) {
    pane.dataset.closing = '';
    requestAnimationFrame(() => setTimeout(() => {
      if (!('closing' in pane.dataset)) return;
      delete pane.dataset.closing;
      if (old.isConnected && !a.classList.contains('has-pane')) pane.replaceChildren();
    }, 0));
  }
  // The hidden list (content-visibility) skipped the cursor's scrolls while reading: catch up now.
  flushScroll();
  paneClosed();
  syncTitle();
}

/** Open a thread in the pane: a prefetched copy paints at once (then only mark read is sent when
 * the row was unread), else the normal request. */
export function openThread(id: string, unread = true): void {
  const pane = document.getElementById('pane');
  const html = threads.get(id);
  wanted = id;
  if (!html || !pane) {
    // Another thread still on screen: clear it, so keys cannot act on it while this one loads.
    const shownId = openArticle()?.dataset.thrid;
    if (pane && shownId && shownId !== id) pane.replaceChildren(Object.assign(document.createElement('div'), { className: 'pane-loading' }));
    void htmx.ajax('get', `/threads/${encodeURIComponent(id)}`, '#pane');
    // Offline the stored copy answers, which does not mark it read on the server: queue that.
    if (unread && queueFirst()) void queueLater('POST', `/threads/${encodeURIComponent(id)}/read`, 'value=true');
    return;
  }
  const idle = !document.activeElement || document.activeElement === document.body || pane.contains(document.activeElement);
  delete pane.dataset.closing;
  htmx.swap(pane, html, { swapStyle: 'innerHTML' } as never, { eventInfo: { target: pane, elt: pane } } as never);
  if (idle) pane.querySelector<HTMLElement>('.thread-body')?.focus({ preventScroll: true });
  if (!unread) return;
  own.add(id);
  const readUrl = `/threads/${encodeURIComponent(id)}/read`;
  if (queueFirst()) { void queueLater('POST', readUrl, 'value=true'); return; }
  void fetch(readUrl, {
    method: 'POST',
    headers: { 'HX-Request': 'true', Accept: 'application/json' },
    body: new URLSearchParams({ value: 'true' }),
  }).then(
    // `own` hides this write's SSE echo, so the unread counts follow here.
    (r) => { if (r.ok) htmx.trigger(document.body, 'mail-changed'); },
    () => void queueLater('POST', readUrl, 'value=true'),
  );
}
/** Open a list row's thread (its unread mark goes at once). */
export function openRow(row: HTMLElement): void {
  const id = row.dataset.thrid;
  if (!id) return;
  const unread = row.classList.contains('unread');
  row.classList.remove('unread');
  openThread(id, unread);
}

/** An own write to a thread: its prefetched copy is stale, its SSE echo must not refetch the list. */
function touched(url: string): void {
  const id = threadIdOf(url);
  if (id) { own.add(id); dropThread(id); }
  if (shown.url) lists.drop(shown.url);
}

/** A write failed for good. Server refusals (4xx) get the plain toast; no answer / 502-504 get the
 * sticky toast with Retry. Either way the list is re-fetched at once, so removed rows come back. */
function failed(url: string, body: URLSearchParams, r: Response | undefined): void {
  refresh();
  if (r && r.status < 500) { toast('That change could not be saved.'); return; }
  failedPost(url, body.toString(), async (batch) => {
    const res = await Promise.all(batch.map((f) => {
      // A retried move is a plain move: no rule (own mail / a blocked sender would refuse it).
      const b = new URLSearchParams(f.body);
      b.delete('always');
      return withRetry(() => fetch(f.url, { method: 'POST', headers: { 'HX-Request': 'true' }, body: b }));
    }));
    batch.forEach((f) => touched(f.url));
    refresh();
    return res.every((x) => x?.ok);
  });
}

// Plain fetch, not htmx.ajax: htmx queues requests per element and would drop all but the
// first and last of a parallel batch.
// v20: 3 retries on no answer / 502-504 (`net.ts`), never on 4xx.
// Offline (native-feel): no connection (or older writes still waiting) puts the write in the
// device queue (`offline-queue.ts`), sent in order once the network answers.
export async function send(url: string, values: Record<string, string>): Promise<void> {
  const body = new URLSearchParams(values);
  touched(url);
  if (queueFirst() && await queueLater('POST', url, body.toString())) return;
  const r = await withRetry(() => fetch(url, { method: 'POST', headers: { 'HX-Request': 'true' }, body }));
  if (!r && await queueLater('POST', url, body.toString())) return;
  if (!r?.ok) {
    failed(url, body, r);
    throw new Error(`POST ${url} failed`);
  }
  suggestFrom(r);
}

/** Rule suggestion (zero plan F2) of a fetch answer: htmx does this for its own requests;
 * suggest-toast.ts shows it. */
export function suggestFrom(r: Response): void {
  const ht = r.headers.get('HX-Trigger');
  if (ht?.includes('"suggest"')) {
    try { htmx.trigger(document.body, 'suggest', (JSON.parse(ht) as { suggest: unknown }).suggest); } catch { /* not JSON */ }
  }
}
const post = (id: string, container: string) => send(`/threads/${encodeURIComponent(id)}/container`, { container });
export const reading = (): boolean => !!app()?.classList.contains('has-pane');
/** The stack head an action applies to as a whole (cursor on a head, nothing picked, no thread open). */
function headTarget(row?: HTMLElement | null): HTMLElement | null {
  if (row) return isHead(row) ? row : null;
  const c = cursor();
  return !reading() && !pickedCount() && c && isHead(c) ? c : null;
}
const stackScope = (head: HTMLElement): Record<string, string> => {
  const st = stackOf(head);
  const scope: Record<string, string> = { key: st?.dataset.stack ?? '' };
  if (st?.dataset.container) scope.container = st.dataset.container;
  return scope;
};
export const refresh = (): void => {
  clearTimeout(idle);
  htmx.trigger(document.body, 'list-stale');
  htmx.trigger(document.body, 'mail-changed');
};
/** After an own move / delete that succeeded: the rows are already gone, so only the sidebar now and
 * the list once actions have paused for 4 s (each new one restarts the wait). */
let idle: ReturnType<typeof setTimeout> | undefined;
export const settle = (): void => {
  htmx.trigger(document.body, 'mail-changed');
  clearTimeout(idle);
  idle = setTimeout(() => htmx.trigger(document.body, 'list-stale'), 4000);
};
const count = (n: number) => (n === 1 ? 'Conversation' : `${n} conversations`);

/** Head label for toasts and the picker: "Stack GitHub · foo/bar". */
const stackName = (head: HTMLElement): string => `Stack ${head.querySelector('.sender')?.textContent?.replace(/\s+/g, ' ').trim() || head.dataset.stack || ''}`;
/** Whole stack under the cursor (move / delete picker context), `null` for threads. */
export const stackContext = (): { name: string; current: string } | null => {
  const head = headTarget();
  return head ? { name: stackName(head), current: stackScope(head).container ?? '' } : null;
};

async function sendJson<T>(url: string, values: Record<string, string>): Promise<T> {
  const body = new URLSearchParams(values);
  touched(url);
  if (!navigator.onLine) {
    // Stack moves need the server's answer (which threads, which rule): never queued.
    toast('Stacks need a connection: nothing was changed.');
    throw new Error('offline');
  }
  const r = await withRetry(() => fetch(url, { method: 'POST', headers: { 'HX-Request': 'true', Accept: 'application/json' }, body }));
  if (!r?.ok) {
    failed(url, body, r);
    throw new Error(`POST ${url} failed`);
  }
  suggestFrom(r);
  return (await r.json()) as T;
}

interface StackRule { id: number; created: boolean; previous: string | null }
interface StackMoved { threads: number; moved: { gm_thrid: number; previous: string }[]; rule: StackRule | null }

/** Move every thread of the stack (the server knows them all, not only the rendered rows);
 * sorting containers also get a stack rule. Undo restores containers and the rule. */
function moveStack(head: HTMLElement, container: string): void {
  const { key, container: from } = stackScope(head);
  if (!key || from === container) return;
  const name = stackName(head);
  removeRows(members(head));
  clearPicks();
  sendJson<StackMoved>('/groups/move', { key, to: container, ...(from ? { from } : {}) }).then((v) => {
    v.moved.forEach((m) => touched(`/threads/${m.gm_thrid}`));
    settle();
    toast(`${name} (${v.threads}) moved to ${NAMES[container] ?? container}${v.rule ? ' · future mail goes there' : ''}`, () => {
      const rule = v.rule;
      void Promise.allSettled([
        ...v.moved.map((m) => post(String(m.gm_thrid), m.previous)),
        ...(rule?.created ? [fetch(`/smart-rules/${rule.id}`, { method: 'DELETE', headers: { 'HX-Request': 'true' } })] : []),
        ...(rule && !rule.created && rule.previous ? [send('/groups/rule', { key, to: rule.previous })] : []),
      ]).then(refresh);
      toast('Stack move undone');
    });
  }, refresh);
}

/** Delete every thread of the stack (Gmail Trash after the undo window); no rule is made. */
function trashStack(head: HTMLElement): void {
  const { key, container: from } = stackScope(head);
  if (!key) return;
  const name = stackName(head);
  removeRows(members(head));
  clearPicks();
  sendJson<{ threads: number; ids: number[] }>('/groups/trash', { key, ...(from ? { from } : {}) }).then((v) => {
    v.ids.forEach((id) => touched(`/threads/${id}`));
    settle();
    if (!v.threads) return; // already deleted elsewhere: rows are gone, nothing to undo
    toast(`${name} (${v.threads}) deleted`, () => {
      void untrashAll(v.ids.map(String));
      toast('Stack delete undone');
    });
  }, refresh);
}

/** Undo deletes; 409 means the undo window has passed. */
const untrash = async (id: string): Promise<number> => {
  const url = `/threads/${encodeURIComponent(id)}/untrash`;
  // Offline: queued behind its delete, so the server undoes it in order.
  if (queueFirst() && await queueLater('POST', url)) return 200;
  return fetch(url, { method: 'POST', headers: { 'HX-Request': 'true' } }).then((r) => r.status).catch(() => 0);
};
const untrashAll = (ids: string[]): Promise<void> =>
  Promise.all(ids.map(untrash))
    .then((codes) => {
      refresh();
      if (codes.some((c) => c === 409)) toast('Too late to undo: already in Gmail’s Trash.');
      else if (codes.some((c) => c < 200 || c >= 300)) toast('That change could not be saved.');
    });

/** What a move / delete applies to: the open thread, else the picked rows, the cursor row
 * or a whole stack. `null` while compose or rules cover the list (single keys must not act
 * on the hidden cursor row). */
export function actionScope(row?: HTMLElement | null): { items: Target[]; rows: HTMLElement[] } | null {
  const art = row ? null : openArticle();
  if (!row && !art && app()?.classList.contains('has-pane')) return null;
  if (art?.dataset.thrid) {
    const r = document.querySelector<HTMLElement>(`#list .thread-row[data-thrid="${CSS.escape(art.dataset.thrid)}"]`);
    return { items: [{ id: art.dataset.thrid, from: art.dataset.container ?? '' }], rows: r ? [r] : [] };
  }
  return targets(row);
}

/** Sender address shown for a thread ("always for …"): its list row's `data-from`. */
const senderOf = (id: string, rows: HTMLElement[]): string => {
  const r = rows.find((x) => x.dataset.thrid === id)
    ?? document.querySelector<HTMLElement>(`#list .thread-row[data-thrid="${CSS.escape(id)}"]`);
  return (r?.dataset.from ?? '').trim().toLowerCase();
};

/** Container of the move targets when they all share one (the picker marks it), and their senders. */
export function moveContext(): { n: number; current: string; senders: string[] } {
  const scope = actionScope();
  const items = scope?.items.filter((t) => t.id) ?? [];
  const froms = new Set(items.map((t) => t.from));
  const senders = [...new Set(items.map((t) => senderOf(t.id, scope?.rows ?? [])).filter(Boolean))];
  return { n: items.length, current: froms.size === 1 ? [...froms][0]! : '', senders };
}

interface SavedRule { kind?: 'sender' | 'stack'; pattern?: string; id?: number; key?: string; title?: string; created: boolean; previous: string | null }
/** Outcome of one move to a sorting container: the rule the server saved, or the sender it refused (blocked). */
interface AlwaysResult { rule: SavedRule | null; blocked?: string }
const SORTING = new Set(['needs-answer', 'feed', 'paper-trail']);

const errorText = async (r: Response): Promise<string> =>
  new DOMParser().parseFromString(await r.text(), 'text/html').body.textContent?.trim() ?? '';

/** Move with `always=1` (also saves a sender rule). A thread with no other sender (my own
 * mail, 400) or a blocked sender (409, the block stays) is moved plainly. */
async function postAlways(id: string, container: string, always = true): Promise<AlwaysResult> {
  const url = `/threads/${encodeURIComponent(id)}/container`;
  const body = new URLSearchParams(always ? { container, always: '1' } : { container });
  // Offline: a plain move waits in the queue; the sender rule needs the server's answer.
  if (queueFirst()) { await post(id, container); return { rule: null }; }
  touched(url);
  const r = await withRetry(() => fetch(url, { method: 'POST', headers: { 'HX-Request': 'true', Accept: 'application/json' }, body }));
  if (r?.status === 400 || r?.status === 409) {
    const blocked = r.status === 409 ? (await errorText(r)).split(' ')[0] || 'sender' : undefined;
    await post(id, container);
    return { rule: null, blocked };
  }
  if (!r?.ok) {
    failed(url, body, r);
    throw new Error('move failed');
  }
  const v = (await r.json()) as { rule: SavedRule | null; blocked?: string };
  return { rule: v.rule, blocked: v.blocked };
}

/** Undo the rule a successful "always" request saved: delete a new one, restore a replaced one. */
function undoRule(r: SavedRule): Promise<unknown> {
  if (r.kind === 'stack') {
    if (r.created) return fetch(`/smart-rules/${r.id}`, { method: 'DELETE', headers: { 'HX-Request': 'true' } });
    return r.previous && r.key ? send('/groups/rule', { key: r.key, to: r.previous }) : Promise.resolve();
  }
  if (!r.pattern) return Promise.resolve();
  if (r.created) return fetch(`/rules/${encodeURIComponent(r.pattern)}`, { method: 'DELETE', headers: { 'HX-Request': 'true' } });
  if (!r.previous) return Promise.resolve();
  return fetch('/rules', { method: 'POST', headers: { 'HX-Request': 'true' }, body: new URLSearchParams({ pattern: r.pattern, container: r.previous }) });
}

/** Still showing toast `msg` (no later action replaced it)? */
const showing = (msg: string) => document.querySelector('#toast-root .toast-body')?.textContent === msg;

/** Move the open thread, the picked rows, the cursor row or a whole stack; offers undo.
 * `always`: also route future mail from each thread's sender there (sender rule). */
export function moveTo(container: string, row?: HTMLElement | null, always = false): void {
  const head = headTarget(row);
  if (head && container === 'todo') return void toast('A stack cannot be moved to To do; open it and pick threads');
  if (head) return moveStack(head, container);
  const scope = actionScope(row);
  if (!scope) return;
  const rs = scope.rows;
  const items = scope.items.filter((t) => t.id && t.from !== container);
  if (!items.length) return;
  closeReader();
  removeRows(rs.filter((r) => items.some((t) => t.id === r.dataset.thrid)));
  clearPicks();
  // Per thread, also for a stack: undo then restores exactly what moved. Settled, so one
  // failure does not hide the rules other requests saved.
  // Sorting targets: the server saves a rule by itself (stack, else sender) unless blocked / own mail.
  const ruled = always || SORTING.has(container);
  const sent = Promise.allSettled(items.map((t) => (ruled ? postAlways(t.id, container, always) : post(t.id, container).then((): AlwaysResult => ({ rule: null })))));
  void sent.then(settle);
  const base = `${count(items.length)} moved to ${NAMES[container] ?? container}`;
  let undone = false;
  const undo = items.some((t) => !t.from) ? undefined : () => {
    undone = true;
    // After the moves themselves: an undo landing first would be overwritten by them.
    void sent.then(async (results) => {
      await Promise.allSettled([
        ...items.map((t) => post(t.id, t.from)),
        ...results.flatMap((r) => (r.status === 'fulfilled' && r.value.rule ? [undoRule(r.value.rule)] : [])),
      ]);
      refresh();
    });
    toast(items.length === 1 ? 'Move undone' : `${items.length} moves undone`);
  };
  toast(base, undo); // origin unknown: no undo to offer
  if (!ruled) return;
  // Name the senders the server actually used once it answered.
  void sent.then((results) => {
    const ok = results.flatMap((r) => (r.status === 'fulfilled' ? [r.value] : []));
    const pats = [...new Set(ok.flatMap((r) => (r.rule?.kind !== 'stack' && r.rule?.pattern ? [r.rule.pattern] : [])))];
    const stacks = [...new Set(ok.flatMap((r) => (r.rule?.kind === 'stack' ? [r.rule.title ?? r.rule.key ?? 'stack'] : [])))];
    const word = always ? 'always for' : 'new mail from';
    const blocked = [...new Set(ok.flatMap((r) => (r.blocked ? [r.blocked] : [])))];
    let msg = base;
    if (pats.length) msg += pats.length === 1 ? ` · ${word} ${pats[0]}${always ? '' : ' will go there'}` : ` · ${word} ${pats.length} senders${always ? '' : ' will go there'}`;
    if (stacks.length) msg += stacks.length === 1 ? ` · new mail in ${stacks[0]} will go there` : ` · new mail in ${stacks.length} stacks will go there`;
    if (blocked.length) msg += ` · ${blocked.length === 1 ? blocked[0] : `${blocked.length} senders`} blocked, not remembered`;
    if (undone || msg === base || !showing(base)) return;
    toast(msg, undo);
  });
}

/** Delete (Gmail Trash after the undo window) the open thread, picked rows, cursor row or stack. */
export function trash(row?: HTMLElement | null): void {
  const head = headTarget(row);
  if (head) return trashStack(head);
  const scope = actionScope(row);
  const ids = [...new Set(scope?.items.map((t) => t.id).filter(Boolean) ?? [])];
  if (!scope || !ids.length) return;
  closeReader();
  removeRows(scope.rows.filter((r) => ids.includes(r.dataset.thrid ?? '')));
  clearPicks();
  const at = (id: string, what: string) => `/threads/${encodeURIComponent(id)}/${what}`;
  const sent = Promise.allSettled(ids.map((id) => send(at(id, 'trash'), {})));
  void sent.then(settle);
  const n = ids.length;
  toast(n === 1 ? 'Conversation deleted' : `${n} conversations deleted`, () => {
    // After the deletes themselves: an untrash landing first would be undone by them.
    void sent.then(() => untrashAll(ids));
    toast(n === 1 ? 'Delete undone' : `${n} deletes undone`);
  });
}

export const archive = (row?: HTMLElement | null): void => moveTo('done', row);
export const waiting = (row?: HTMLElement | null): void => moveTo('waiting', row);
export const undo = (): void => { if (runUndo()) cursorToRestored(); };

/** "Todo in kaihuman" (`p`): the console opens in a new tab with the todo prefilled; it never saves by itself. */
export function kaihuman(): void {
  const c = currentThread();
  if (!c) return;
  const subject = c.row
    ? c.row.querySelector<HTMLElement>('.subject')?.textContent ?? ''
    : document.querySelector<HTMLElement>('article.thread h1')?.textContent ?? '';
  const app = document.querySelector<HTMLMetaElement>('meta[name=kaihuman-app-url]')?.content ?? '';
  const url = todoLink(app, subject, `${location.origin}/threads/${encodeURIComponent(c.id)}`);
  window.open(url, '_blank', 'noopener');
}

/** Text selected in the open conversation when the reply started (quote "Selection only"). */
let selection = '';
export const takeReplySelection = (): string => { const s = selection; selection = ''; return s; };

/** Reply view: `reply` (r), `all` (a), `forward` (Shift F). */
export function reply(mode: 'reply' | 'all' | 'forward' = 'reply'): void {
  const c = currentThread();
  if (!c) return;
  const sel = window.getSelection();
  const node = sel?.anchorNode;
  const el = node instanceof Element ? node : node?.parentElement;
  selection = sel && el?.closest('#pane .thread') && !el.closest('form') ? sel.toString().trim() : '';
  const place = replyPlace(mode, c.id, openArticle()?.dataset.thrid ?? null);
  if (place === 'pane') { void htmx.ajax('get', composeUrl(c.id, mode, false), '#pane'); return; }
  // v22 WP-B: the form goes under the thread, so the mail being answered stays in view.
  if (place === 'open-then-slot') {
    if (c.row) openRow(c.row); else openThread(c.id);
  }
  void whenSlot(c.id).then((slot) => {
    if (!slot) return void htmx.ajax('get', composeUrl(c.id, mode, false), '#pane');
    return htmx.ajax('get', composeUrl(c.id, mode, true), { target: slot, swap: 'innerHTML' }).then(() => showSlot(slot));
  });
}

/** Scroll `.thread-body` so Send is in view while the answered mail keeps part of the screen. */
export function showSlot(slot: HTMLElement): void {
  const sc = slot.closest<HTMLElement>('.thread-body');
  if (!sc) return;
  const top = slot.getBoundingClientRect().top - sc.getBoundingClientRect().top + sc.scrollTop;
  sc.scrollTop = replyScroll(top, slot.offsetHeight, sc.clientHeight, 220);
}

/** The open thread's `#reply-slot` once it is there (a thread being opened paints soon). */
function whenSlot(id: string): Promise<HTMLElement | null> {
  const find = () => document.querySelector<HTMLElement>(`#pane article[data-thrid="${CSS.escape(id)}"] #reply-slot`);
  const now = find();
  if (now) return Promise.resolve(now);
  const pane = document.getElementById('pane');
  if (!pane) return Promise.resolve(null);
  return new Promise((done) => {
    const mo = new MutationObserver(() => { const s = find(); if (s) { stop(); done(s); } });
    const stop = () => { mo.disconnect(); clearTimeout(t); };
    const t = setTimeout(() => { stop(); done(null); }, 5000);
    mo.observe(pane, { childList: true, subtree: true });
  });
}

export const compose = (): void => void htmx.ajax('get', '/compose', '#pane');
export const sendersRules = (): void => void htmx.ajax('get', '/smart-rules', '#pane');
export const openCursor = (): void => {
  const c = cursor();
  if (c && !isHead(c) && c.dataset.thrid) openRow(c);
};

// ── Labels, needs-you flag, stack read ──────────────────────────────────────
const labelsOf = (el: HTMLElement): string[] => {
  try { return JSON.parse(el.dataset.labels ?? '[]') as string[]; } catch { return []; }
};
const reopen = () => {
  const id = openArticle()?.dataset.thrid;
  if (id) { dropThread(id); openThread(id, false); }
};

/** Elements a label / flag action applies to (open thread, picked rows, cursor row or stack members). */
function subjects(): HTMLElement[] {
  const art = openArticle();
  if (art) return [art];
  if (reading()) return [];
  return targets().rows;
}
export const subjectCount = (): number => subjects().length;
/** True when every subject already carries the label (the picker then removes it). */
export const hasLabel = (label: string): boolean => {
  const s = subjects();
  return s.length > 0 && s.every((el) => labelsOf(el).includes(label));
};

export function applyLabel(label: string, op: 'add' | 'remove', quiet = false): void {
  const s = subjects();
  if (!s.length || !label.trim()) return;
  // Only threads whose state really changes, so undo restores exactly those.
  const ids = s.filter((el) => labelsOf(el).includes(label) !== (op === 'add')).map((el) => el.dataset.thrid!).filter(Boolean);
  if (!ids.length) return;
  const sent = Promise.all(ids.map((id) => send(`/threads/${encodeURIComponent(id)}/labels`, { label, op })));
  const done = () => { refresh(); reopen(); };
  void sent.then(done, done);
  if (quiet) return;
  const what = ids.length === 1 ? '' : ` on ${ids.length} conversations`;
  toast(op === 'add' ? `Labeled “${label}”${what}` : `Removed “${label}”${what}`, () => {
    // Undo per thread: the cursor may have moved since.
    const back = op === 'add' ? 'remove' : 'add';
    const undone = () => { refresh(); reopen(); };
    void Promise.all(ids.map((id) => send(`/threads/${encodeURIComponent(id)}/labels`, { label, op: back }))).then(undone, undone);
    toast('Label change undone');
  });
}

/** Toggle the "needs you" flag on the open thread or the cursor row. */
export function toggleNeeds(): void {
  const el = openArticle() ?? (reading() ? null : cursor());
  const id = el?.dataset.thrid;
  if (!el || !id) return;
  const on = el.dataset.needs !== '1';
  const done = () => { refresh(); reopen(); };
  void send(`/threads/${encodeURIComponent(id)}/needs-action`, { value: String(on) }).then(done, done);
  toast(on ? 'Flagged: needs you' : 'Flag cleared');
}

/** Dev view enabled (the sidebar only links it then). */
export const devEnabled = (): boolean => !!document.querySelector('#sidebar a[href="#dev"]');

/** `g` then a key (also shown on empty states and in the palette). */
export const GOTO: Record<string, string> = {
  s: '/containers/screener', a: '/containers/needs-answer', w: '/containers/waiting', f: '/containers/feed',
  r: '/containers/paper-trail', e: '/containers/done', n: '/view/needs-action', o: '/overview', h: '/today', c: '/categories',
  t: '/view/todos', y: '/zero', b: '/home', k: '/calendar', p: '/settings', j: '/projects', q: '/sweep',
};

/** Show a list view (container, cross-container view, overview). */
export function goList(url: string): void {
  disarmAdvance();
  closeReader();
  void htmx.ajax('get', url, '#list');
}

export function goDev(): void {
  if (!devEnabled()) return;
  closeReader();
  void htmx.ajax('get', '/dev', '#list');
}

/** Move the open thread, picked rows or cursor row to Dev (Gmail label "Dev"). */
export function moveToDev(): void {
  const ids = subjects().map((el) => el.dataset.thrid).filter((id): id is string => !!id);
  if (!ids.length) return;
  const done = () => { refresh(); reopen(); };
  void Promise.all(ids.map((id) => send(`/threads/${encodeURIComponent(id)}/dev`, {}))).then(done, done);
  toast(ids.length === 1 ? 'Moved to Dev' : `Moved ${ids.length} conversations to Dev`);
}

/** Mark a whole stack read (single threads are marked read by opening them). */
export function markStackRead(row?: HTMLElement | null): boolean {
  const head = headTarget(row);
  if (!head || !stackScope(head).key) return false;
  void send('/groups/action', { ...stackScope(head), action: 'read' }).then(refresh, refresh);
  head.classList.remove('unread');
  members(head).forEach((m) => m.classList.remove('unread'));
  head.querySelector('.chip-new')?.remove();
  toast('Stack marked read');
  return true;
}

export async function fetchLabels(): Promise<string[]> {
  try {
    const r = await fetch('/labels', { headers: { Accept: 'application/json' } });
    if (!r.ok) return [];
    return ((await r.json()) as { name: string }[]).map((l) => l.name);
  } catch { return []; }
}
