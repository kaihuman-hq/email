import { Show, createSignal, onCleanup, onMount } from 'solid-js';
import { defineIsland } from '@cascivo/solid';

type Props = { id: string; seconds: number; root: HTMLElement };

/** Undo of each toast still counting down, newest last (v22 WP-C: `z` right after a send). */
const live: Array<() => void> = [];
/** Cancels the newest send whose countdown still runs; false when there is none (then `z` is the
 * list undo). */
export function undoLastSend(): boolean {
  const u = live.pop();
  if (!u) return false;
  u();
  return true;
}

function UndoToast(p: Props) {
  const [left, setLeft] = createSignal(p.seconds);
  const [msg, setMsg] = createSignal<string | null>(null);
  const [failed, setFailed] = createSignal(false);
  let counting = true;
  let timer: ReturnType<typeof setInterval> | undefined;
  let safety: ReturnType<typeof setTimeout> | undefined;
  let removal: ReturnType<typeof setTimeout> | undefined;
  const finish = (delay = 1500) => { clearTimeout(removal); removal = setTimeout(() => p.root.remove(), delay); };
  const apply = (status: string) => {
    switch (status) {
      case 'sending': setMsg('Sending…'); break;
      case 'queued': setMsg('Retrying…'); break;
      case 'sent': setMsg('Sent'); clearTimeout(safety); finish(1500); break;
      case 'sent_unarchived': setMsg('Sent (saving to Sent Mail…)'); clearTimeout(safety); finish(3000); break;
      case 'failed': setMsg('Send failed'); setFailed(true); clearTimeout(safety); clearTimeout(removal); break;
    }
  };
  // Background tabs throttle the countdown: the server may report before it ends.
  // Any status means the undo window is over, so stop counting and show it.
  const onStatus = (e: Event) => {
    const d = (e as CustomEvent<{ id: string; status: string }>).detail;
    if (!d || d.id !== p.id) return;
    if (counting) { endCountdown(); }
    apply(d.status);
  };
  const endCountdown = () => {
    forget();
    clearInterval(timer);
    counting = false;
    if (!msg()) setMsg('Sending…');
    safety = setTimeout(() => p.root.remove(), 120_000);
  };
  const forget = () => { const i = live.indexOf(undo); if (i >= 0) live.splice(i, 1); };
  onMount(() => {
    live.push(undo);
    window.addEventListener('outbox-status', onStatus);
    timer = setInterval(() => {
      setLeft((n) => n - 1);
      if (left() <= 0 && counting) endCountdown();
    }, 1000);
  });
  onCleanup(() => {
    forget();
    clearInterval(timer);
    clearTimeout(safety);
    clearTimeout(removal);
    window.removeEventListener('outbox-status', onStatus);
  });
  const undo = async () => {
    forget();
    clearInterval(timer);
    counting = false;
    try {
      const r = await fetch('/outbox/' + encodeURIComponent(p.id), { method: 'DELETE' });
      setMsg(r.ok ? 'Cancelled' : 'Too late');
      // The draft is given back to the compose view (src/sent.ts).
      if (r.ok) window.dispatchEvent(new CustomEvent('outbox-cancelled', { detail: { id: p.id } }));
    } catch {
      setMsg('Too late');
    }
    finish();
  };
  return (
    <span class="toast-body">
      <Show when={msg()} fallback={<>Sending… {left()}s <button type="button" onClick={undo}>Undo</button></>}>
        {msg()}
      </Show>
      <Show when={failed()}>
        <button type="button" class="toast-close" aria-label="Dismiss" onClick={() => p.root.remove()}>×</button>
      </Show>
    </span>
  );
}

const mount = defineIsland(UndoToast);
export const undoToast = (el: HTMLElement): void => {
  const props: Props = { id: el.dataset.outboxId ?? '', seconds: Number(el.dataset.seconds ?? 10), root: el };
  el.textContent = '';
  mount(el, props);
};
