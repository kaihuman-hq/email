import { Show, createSignal, onCleanup, onMount } from 'solid-js';
import { defineIsland } from '@cascivo/solid';

type Props = { id: string; seconds: number; root: HTMLElement };

function UndoToast(p: Props) {
  const [left, setLeft] = createSignal(p.seconds);
  const [msg, setMsg] = createSignal<string | null>(null);
  const [failed, setFailed] = createSignal(false);
  let counting = true;
  let timer: ReturnType<typeof setInterval> | undefined;
  let safety: ReturnType<typeof setTimeout> | undefined;
  let removal: ReturnType<typeof setTimeout> | undefined;
  const finish = (delay = 1500) => { clearTimeout(removal); removal = setTimeout(() => p.root.remove(), delay); };
  const onStatus = (e: Event) => {
    const d = (e as CustomEvent<{ id: string; status: string }>).detail;
    if (!d || d.id !== p.id || counting) return;
    switch (d.status) {
      case 'sending': setMsg('Sending…'); break;
      case 'queued': setMsg('Retrying…'); break;
      case 'sent': setMsg('Sent'); clearTimeout(safety); finish(1500); break;
      case 'sent_unarchived': setMsg('Sent (saving to Sent Mail…)'); clearTimeout(safety); finish(3000); break;
      case 'failed': setMsg('Send failed'); setFailed(true); clearTimeout(safety); clearTimeout(removal); break;
    }
  };
  onMount(() => {
    window.addEventListener('outbox-status', onStatus);
    timer = setInterval(() => {
      setLeft((n) => n - 1);
      if (left() <= 0) {
        clearInterval(timer);
        counting = false;
        if (!msg()) setMsg('Sending…');
        safety = setTimeout(() => p.root.remove(), 120_000);
      }
    }, 1000);
  });
  onCleanup(() => {
    clearInterval(timer);
    clearTimeout(safety);
    clearTimeout(removal);
    window.removeEventListener('outbox-status', onStatus);
  });
  const undo = async () => {
    clearInterval(timer);
    counting = false;
    try {
      const r = await fetch('/outbox/' + encodeURIComponent(p.id), { method: 'DELETE' });
      setMsg(r.ok ? 'Cancelled' : 'Too late');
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
