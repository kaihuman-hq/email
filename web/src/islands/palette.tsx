import { For, createMemo, createSignal, onCleanup, onMount, Show } from 'solid-js';
import { defineIsland } from '@cascivo/solid';
import htmx from 'htmx.org';
import { archive, currentThread, kaihuman, moveTo, reply, sendersRules } from './actions';
import { toggleTheme } from '../theme';

interface Cmd { group: string; label: string; key?: string; run: () => void }

const CONTAINERS: [string, string][] = [
  ['screener', 'Screener'],
  ['needs-answer', 'Needs answer'],
  ['waiting', 'Waiting'],
  ['feed', 'Feed'],
  ['paper-trail', 'Paper trail'],
  ['done', 'Done'],
];
const commands: Cmd[] = [
  { group: 'Actions', label: 'Compose new message', key: 'c', run: () => void htmx.ajax('get', '/compose', '#pane') },
  { group: 'Actions', label: 'Search mail', key: '/', run: () => document.getElementById('q')?.focus() },
  { group: 'Actions', label: 'Sender rules', run: sendersRules },
  { group: 'Actions', label: 'Toggle light / dark theme', run: toggleTheme },
  ...CONTAINERS.map(([c, name]) => ({
    group: 'Go to',
    label: name,
    run: () => {
      document.getElementById('app')?.classList.remove('has-pane');
      void htmx.ajax('get', `/containers/${c}`, '#list');
    },
  })),
];
const threadCommands: Cmd[] = [
  { group: 'Conversation', label: 'Reply', key: 'r', run: reply },
  { group: 'Conversation', label: 'Mark done', key: 'e', run: archive },
  { group: 'Conversation', label: 'Move to Waiting', key: 'w', run: () => moveTo('waiting') },
  { group: 'Conversation', label: 'Move to Needs answer', run: () => moveTo('needs-answer') },
  { group: 'Conversation', label: 'Move to Feed', run: () => moveTo('feed') },
  { group: 'Conversation', label: 'Move to Paper trail', run: () => moveTo('paper-trail') },
  { group: 'Conversation', label: 'Send to kaihuman', key: 'p', run: kaihuman },
];

function fuzzy(q: string, s: string): boolean {
  let i = 0;
  const t = s.toLowerCase();
  for (const ch of q.toLowerCase()) {
    if (ch === ' ') continue;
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
  let list: HTMLUListElement | undefined;
  let opener: Element | null = null;
  const [all, setAll] = createSignal<Cmd[]>(commands);
  const items = createMemo(() => all().filter((c) => fuzzy(q(), `${c.group} ${c.label}`)));
  const show = () => {
    opener = document.activeElement;
    setAll(currentThread() ? [...threadCommands, ...commands] : commands);
    setQ('');
    setSel(0);
    setOpen(true);
    queueMicrotask(() => input?.focus());
  };
  const close = () => {
    setOpen(false);
    if (opener instanceof HTMLElement) opener.focus();
  };
  const run = (c?: Cmd) => { close(); c?.run(); };
  const go = (d: number) => {
    const n = items().length;
    if (!n) return;
    setSel((s) => (s + d + n) % n);
    list?.querySelector('.active')?.scrollIntoView({ block: 'nearest' });
  };
  onMount(() => {
    window.addEventListener('open-palette', show);
    onCleanup(() => window.removeEventListener('open-palette', show));
  });
  const onKey = (e: KeyboardEvent) => {
    if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); close(); }
    else if (e.key === 'ArrowDown') { e.preventDefault(); go(1); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); go(-1); }
    else if (e.key === 'Enter') { e.preventDefault(); run(items()[sel()]); }
  };
  return (
    <Show when={open()}>
      <div class="palette-backdrop" onClick={close}>
        <div class="palette" role="dialog" aria-modal="true" aria-label="Command palette" onClick={(e) => e.stopPropagation()}>
          <div class="palette-input">
            <svg class="icon" viewBox="0 0 24 24" aria-hidden="true"><circle cx="11" cy="11" r="7" /><path d="M20 20l-4-4" /></svg>
            <input
              ref={input}
              value={q()}
              placeholder="Type a command or container…"
              role="combobox"
              aria-expanded="true"
              aria-controls="palette-list"
              aria-activedescendant={items().length ? `palette-opt-${sel()}` : undefined}
              onInput={(e) => { setQ(e.currentTarget.value); setSel(0); }}
              onKeyDown={onKey}
            />
            <kbd>Esc</kbd>
          </div>
          <ul id="palette-list" role="listbox" ref={list}>
            <For each={items()} fallback={<li class="none">No matching commands</li>}>
              {(c, i) => (
                <>
                  <Show when={i() === 0 || items()[i() - 1]!.group !== c.group}>
                    <li class="group" role="presentation">{c.group}</li>
                  </Show>
                  <li
                    id={`palette-opt-${i()}`}
                    role="option"
                    class="item"
                    aria-selected={i() === sel()}
                    classList={{ active: i() === sel() }}
                    onMouseMove={() => setSel(i())}
                    onClick={() => run(c)}
                  >
                    <span>{c.label}</span>
                    <Show when={c.key}><kbd>{c.key}</kbd></Show>
                  </li>
                </>
              )}
            </For>
          </ul>
          <div class="palette-foot"><span><kbd>↑</kbd> <kbd>↓</kbd> move</span><span><kbd>↵</kbd> run</span><span><kbd>Esc</kbd> close</span></div>
        </div>
      </div>
    </Show>
  );
}

const mount = defineIsland(Palette);
export const palette = (el: HTMLElement): void => mount(el);
