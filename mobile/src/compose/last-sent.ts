// The last sent forms by outbox id: an undone send reopens its compose with everything.
import { router } from 'expo-router';
import { currentApi } from '../data/session';
import { onSendUndone } from '../actions/run';
import { draftKey, toServer, type Form } from './draft-core.ts';

export interface Sent { form: Form; thread?: string; quote: 'below' | 'none' }
const sent = new Map<string, Sent>();

export function rememberSent(outbox: string, s: Sent) {
  sent.set(outbox, s);
  for (const k of [...sent.keys()].slice(0, Math.max(0, sent.size - 10))) sent.delete(k);
}
export const sentForm = (outbox: string): Sent | undefined => sent.get(outbox);

let installed = false;
/** One global listener: undone send -> form back as the draft, compose reopens with `restore`. */
export function installSendUndo(push: (href: string) => void = (h) => router.push(h as never)) {
  if (installed) return;
  installed = true;
  onSendUndone((id) => {
    const s = sent.get(id);
    if (!s) return;
    const key = draftKey(s.thread);
    currentApi().draft.put(key, toServer(s.form, Date.now())).catch(() => {});
    const q = new URLSearchParams({ mode: s.form.mode, restore: id });
    if (s.thread) q.set('thread', s.thread);
    push(`/compose?${q.toString()}`);
  });
}
installSendUndo();
