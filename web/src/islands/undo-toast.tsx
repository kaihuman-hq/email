import { Show, createSignal, onCleanup, onMount } from 'solid-js';
import { defineIsland } from '@cascivo/solid';

type Props = { id: string; seconds: number; root: HTMLElement };

function UndoToast(p: Props) {
  const [left, setLeft] = createSignal(p.seconds);
  const [msg, setMsg] = createSignal<string | null>(null);
  let timer: ReturnType<typeof setInterval> | undefined;
  const finish = (delay = 1500) => setTimeout(() => p.root.remove(), delay);
  onMount(() => {
    timer = setInterval(() => {
      setLeft((n) => n - 1);
      if (left() <= 0) { clearInterval(timer); if (!msg()) { setMsg('Sent'); } finish(1000); }
    }, 1000);
  });
  onCleanup(() => clearInterval(timer));
  const undo = async () => {
    clearInterval(timer);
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
    </span>
  );
}

const mount = defineIsland(UndoToast);
export const undoToast = (el: HTMLElement): void => {
  const props: Props = { id: el.dataset.outboxId ?? '', seconds: Number(el.dataset.seconds ?? 10), root: el };
  el.textContent = '';
  mount(el, props);
};
