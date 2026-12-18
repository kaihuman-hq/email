// Every action goes through runOps: rows leave at once (optimistic), `/actions` runs, the pill
// offers Undo (or Retry), failures put the rows back. Lists subscribe with onActions().
import type { ActionsOut, Op, SendOut } from '../api/types';
import { currentApi } from '../data/session';
import { acceptedText, outcomeOf, idsOf, restoreOnFailure, UNDO_MS, INFO_MS, ERROR_MS, SUGGEST_MS } from './pill-core.ts';
import type { SuggestAction, SuggestNow } from '../api/types';
import { showPill, hidePill } from './pill';
import { haptics } from './haptics';

export type ActionEvent =
  | { type: 'hide'; ids: string[]; keys: string[] }      // remove these rows now
  | { type: 'restore'; ids: string[]; keys: string[] }   // put them back (undo / failure)
  | { type: 'changed'; out?: ActionsOut };                // server state changed: refetch counts / lists
const subs = new Set<(e: ActionEvent) => void>();

/** Subscribe to action events; returns the unsubscribe function. */
export function onActions(fn: (e: ActionEvent) => void): () => void {
  subs.add(fn);
  return () => { subs.delete(fn); };
}
const emit = (e: ActionEvent) => subs.forEach((f) => { try { f(e); } catch { /* a listener must not stop others */ } });

/** Stack keys an op list touches (`stack_done` / `stack_trash`). */
const keysOf = (ops: Op[]) => ops.flatMap((o) => ('key' in o ? [o.key] : []));

export interface RunOpts {
  /** No pill (the caller shows its own, e.g. Clear's quiet flow). */
  quiet?: boolean;
  /** Extra row ids to hide (e.g. a screened sender's threads). */
  hide?: string[];
}

export async function runOps(ops: Op[], label: string, opts: RunOpts = {}): Promise<ActionsOut> {
  const hide = opts.hide ?? [];
  const ids = [...new Set([...idsOf(ops), ...hide])];
  const keys = keysOf(ops);
  emit({ type: 'hide', ids, keys });
  let out: ActionsOut;
  try {
    out = await currentApi().actions(ops);
  } catch (e) {
    emit({ type: 'restore', ids, keys });
    haptics.warning();
    if (!opts.quiet) showPill({ kind: 'error', text: 'Offline · not done', retry: ops, label, ms: ERROR_MS });
    throw e;
  }
  const o = outcomeOf(label, ops, out);
  // Rows of ops that worked stay hidden; Undo puts them back (the extra hides too).
  let hidden = ids;
  if (o.failed) {
    const retry = o.retry ?? [];
    const back = restoreOnFailure(ops, retry, hide);
    emit({ type: 'restore', ids: back, keys: keysOf(retry) });
    hidden = ids.filter((id) => !back.includes(id));
    haptics.warning();
  }
  emit({ type: 'changed', out });
  if (!opts.quiet) {
    const sug = o.suggest ? { suggest: o.suggest } : {};
    if (o.kind === 'undo') showPill({ kind: 'undo', text: o.text, undo: o.undo, hidden, label, ms: o.suggest ? SUGGEST_MS : UNDO_MS, ...sug });
    else if (o.kind === 'error') showPill({ kind: 'error', text: o.text, retry: o.retry, undo: o.undo, hidden, label, ms: ERROR_MS });
    else showPill({ kind: 'info', text: o.text, ms: o.suggest ? SUGGEST_MS : INFO_MS, ...sug });
  }
  return out;
}

/** Undo: post the inverse ops unchanged; the rows come back (`hidden` = every row the action hid). */
export async function undoOps(undo: Op[], pillId?: number, hidden: string[] = []): Promise<void> {
  hidePill(pillId);
  const ids = [...new Set([...idsOf(undo), ...hidden])];
  try {
    const out = await currentApi().actions(undo);
    emit({ type: 'restore', ids, keys: keysOf(undo) });
    emit({ type: 'changed', out });
    showPill({ kind: 'info', text: 'Undone', ms: 1600 });
  } catch {
    haptics.warning();
    showPill({ kind: 'error', text: "Couldn't undo", ms: ERROR_MS });
  }
}

/** Accept a rule suggestion from a pill: the rule is saved and runs on matching mail already here. */
export async function acceptSuggestion(s: SuggestNow, a: SuggestAction, pillId?: number): Promise<void> {
  hidePill(pillId);
  try {
    const r = await currentApi().suggestionAccept({ key: s.key, action: a.id, ...(a.days ? { days: a.days } : {}), ...(a.to ? { to: a.to } : {}), apply: true });
    haptics.success();
    emit({ type: 'changed' });
    showPill({ kind: 'info', text: acceptedText(r.applied), ms: INFO_MS });
  } catch {
    haptics.warning();
    showPill({ kind: 'error', text: "Couldn't save the rule", ms: ERROR_MS });
  }
}

/** "Not now": the server silences the suggestion for a while. */
export async function dismissSuggestion(s: SuggestNow, pillId?: number): Promise<void> {
  hidePill(pillId);
  await currentApi().suggestionDismiss(s.key).catch(() => {});
}

/** Retry failed ops under the action's own label. */
export function retryOps(ops: Op[], pillId?: number, label = 'Done') {
  hidePill(pillId);
  return runOps(ops, label).catch(() => {});
}

// ── Send ────────────────────────────────────────────────────────────────────
type SendUndone = (outboxId: string) => void;
const sendSubs = new Set<SendUndone>();

/** Compose listens: an undone send reopens its sheet with everything. */
export function onSendUndone(fn: SendUndone): () => void {
  sendSubs.add(fn);
  return () => { sendSubs.delete(fn); };
}

/** "Sent · Undo" with a ring until `undo_until`. */
export function sentPill(out: SendOut, text = 'Sent') {
  showPill({ kind: 'sent', text, outbox: out.outbox_id, until: out.undo_until * 1000 });
  emit({ type: 'changed' });
}

export async function undoSend(outboxId: string, pillId?: number): Promise<void> {
  hidePill(pillId);
  try {
    await currentApi().cancelSend(outboxId);
    sendSubs.forEach((f) => f(outboxId));
    emit({ type: 'changed' });
  } catch {
    haptics.warning();
    showPill({ kind: 'error', text: 'Too late · already sent', ms: ERROR_MS });
  }
}
