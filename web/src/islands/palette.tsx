import { For, createMemo, createSignal, onCleanup, onMount, Show } from 'solid-js';
import { defineIsland } from '@cascivo/solid';
import htmx from 'htmx.org';
import { archive, currentThread, kaihuman, moveTo, reply, sendersRules } from './actions';

interface Cmd { label: string; run: () => void }

const CONTAINERS = ['screener', 'needs-answer', 'waiting', 'feed', 'paper-trail', 'done'];
const commands: Cmd[] = [
  ...CONTAINERS.map((c) => ({
    label: `Go to ${c}`,
    run: () => void htmx.ajax('get', `/containers/${c}`, '#list'),
  })),
  { label: 'Search…', run: () => document.getElementById('q')?.focus() },
  { label: 'Compose new', run: () => void htmx.ajax('get', '/compose', '#pane') },
  { label: 'Sender rules', run: sendersRules },
];
const threadCommands: Cmd[] = [
  { label: 'Archive thread', run: archive },
  { label: 'Move to waiting', run: () => moveTo('waiting') },
  { label: 'Move to needs answer', run: () => moveTo('needs-answer') },
  { label: 'Move to feed', run: () => moveTo('feed') },
  { label: 'Move to paper trail', run: () => moveTo('paper-trail') },
  { label: 'Send to kaihuman', run: kaihuman },
  { label: 'Reply', run: reply },
];

function fuzzy(q: string, s: string): boolean {
  let i = 0;
  const t = s.toLowerCase();
  for (const ch of q.toLowerCase()) {
    i = t.indexOf(ch, i);
    if (i < 0) return false;
    i++;
  }
  return true;
}

function Palette() {
  const [open, setOpen] = createSignal(false);
  const [q, setQ] = createSignal('');
  const [sel, setSel] = createSignal(0);
  let input: HTMLInputElement | undefined;
  const [all, setAll] = createSignal<Cmd[]>(commands);
  const items = createMemo(() => all().filter((c) => fuzzy(q(), c.label)));
  const show = () => { setAll(currentThread() ? [...threadCommands, ...commands] : commands); setQ(''); setSel(0); setOpen(true); queueMicrotask(() => input?.focus()); };
  const close = () => setOpen(false);
  const run = (c?: Cmd) => { close(); c?.run(); };
  onMount(() => {
    window.addEventListener('open-palette', show);
    onCleanup(() => window.removeEventListener('open-palette', show));
  });
  const onKey = (e: KeyboardEvent) => {
    if (e.key === 'Escape') { e.preventDefault(); close(); }
    else if (e.key === 'ArrowDown') { e.preventDefault(); setSel((s) => Math.min(s + 1, items().length - 1)); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); setSel((s) => Math.max(s - 1, 0)); }
    else if (e.key === 'Enter') { e.preventDefault(); run(items()[sel()]); }
  };
  return (
    <Show when={open()}>
      <div class="palette-backdrop" onClick={close}>
        <div class="palette" role="dialog" aria-label="Command palette" onClick={(e) => e.stopPropagation()}>
          <input
            ref={input}
            value={q()}
            placeholder="type a command…"
            onInput={(e) => { setQ(e.currentTarget.value); setSel(0); }}
            onKeyDown={onKey}
          />
          <ul role="listbox">
            <For each={items()}>
              {(c, i) => (
                <li role="option" aria-selected={i() === sel()} classList={{ active: i() === sel() }} onClick={() => run(c)}>
                  {c.label}
                </li>
              )}
            </For>
          </ul>
        </div>
      </div>
    </Show>
  );
}

const mount = defineIsland(Palette);
export const palette = (el: HTMLElement): void => mount(el);
