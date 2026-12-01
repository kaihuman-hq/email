import { For, createMemo, createSignal, onCleanup, onMount, Show } from 'solid-js';
import { defineIsland } from '@cascivo/solid';
import htmx from 'htmx.org';
import { applyLabel, archive, closeReader, compose, currentThread, devEnabled, fetchLabels, goDev, hasLabel, kaihuman, moveTo, moveToDev, reply, sendersRules, subjectCount, toggleNeeds, undo } from './actions';
import { targets } from '../list';
import { stateCount, stateThreadCommands, stateViews, whenHint, whenItems } from './state';
import { loadVisibleImages } from '../images';
import { toggleHelp, togglePreview } from '../view';
import { toggleTheme } from '../theme';
import { exportContacts, exportThreads, exportView } from '../export';
import { openScheduled, openSnippets, unsubscribe } from './compose-extra';

interface Cmd { group: string; label: string; key?: string; run: () => void; dev?: boolean }

const CONTAINERS: [string, string][] = [
  ['screener', 'Screener'],
  ['needs-answer', 'Needs answer'],
  ['waiting', 'Waiting'],
  ['feed', 'Feed'],
  ['paper-trail', 'Paper trail'],
  ['done', 'Done'],
];
const commands: Cmd[] = [
  { group: 'Actions', label: 'Compose new message', key: 'c', run: compose },
  { group: 'Actions', label: 'Search mail', key: '/', run: () => document.getElementById('q')?.focus() },
  { group: 'Actions', label: 'Rules', run: sendersRules },
  { group: 'Actions', label: 'Snippets', run: openSnippets },
  { group: 'Go to', label: 'Needs you', run: () => { closeReader(); void htmx.ajax('get', '/view/needs-action', '#list'); } },
  { group: 'Go to', label: 'Dev', key: 'g d', dev: true, run: goDev },
  { group: 'Go to', label: 'Spam', run: () => { closeReader(); void htmx.ajax('get', '/spam', '#list'); } },
  { group: 'Actions', label: 'Undo last move', key: 'z', run: undo },
  { group: 'Export', label: 'Export current view (Markdown zip)', run: () => exportView('zip') },
  { group: 'Export', label: 'Export current view (Markdown combined)', run: () => exportView('combined') },
  { group: 'Export', label: 'Export senders CSV', run: () => exportContacts('senders') },
  { group: 'Export', label: 'Export recipients CSV', run: () => exportContacts('recipients') },
  { group: 'Export', label: 'Export all contacts CSV', run: () => exportContacts('all') },
  { group: 'Go to', label: 'Scheduled', run: openScheduled },
  ...stateViews,
  { group: 'View', label: 'Load remote images', key: 'i', run: loadVisibleImages },
  { group: 'View', label: 'Toggle preview pane', key: 'v', run: togglePreview },
  { group: 'View', label: 'Toggle light / dark theme', run: toggleTheme },
  { group: 'View', label: 'Keyboard shortcuts', key: '?', run: toggleHelp },
  ...CONTAINERS.map(([c, name]) => ({
    group: 'Go to',
    label: name,
    run: () => {
      closeReader();
      void htmx.ajax('get', `/containers/${c}`, '#list');
    },
  })),
];
// Move targets: also the whole list of the `m` picker.
const moveCommands: Cmd[] = [
  { group: 'Move to', label: 'Done', key: 'e', run: () => archive() },
  { group: 'Move to', label: 'Waiting', key: 'w', run: () => moveTo('waiting') },
  { group: 'Move to', label: 'Needs answer', run: () => moveTo('needs-answer') },
  { group: 'Move to', label: 'Feed', run: () => moveTo('feed') },
  { group: 'Move to', label: 'Paper trail', run: () => moveTo('paper-trail') },
];
const threadCommands: Cmd[] = [
  { group: 'Conversation', label: 'Reply', key: 'r', run: reply },
  { group: 'Conversation', label: 'Label…', key: 'l', run: () => window.dispatchEvent(new CustomEvent('open-palette', { detail: { mode: 'label' } })) },
  { group: 'Conversation', label: 'Flag or unflag “needs you”', key: 'n', run: toggleNeeds },
  { group: 'Conversation', label: 'Move to Dev', dev: true, run: moveToDev },
  { group: 'Conversation', label: 'Send to kaihuman', key: 'p', run: kaihuman },
  { group: 'Export', label: 'Export this conversation (Markdown)', run: () => { const t = currentThread(); if (t) exportThreads([t.id], 'combined'); } },
  ...stateThreadCommands,
  { group: 'Conversation', label: 'Unsubscribe', key: 'U', run: () => void unsubscribe() },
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
  const [hint, setHint] = createSignal('');
  const [mode, setMode] = createSignal('');
  const items = createMemo(() => {
    if (mode() === 'snooze' || mode() === 'remind') return whenItems(mode(), q());
    if (mode() !== 'label') return all().filter((c) => fuzzy(q(), `${c.group} ${c.label}`));
    const name = q().trim();
    const hits = all().filter((c) => fuzzy(name, c.label));
    // Typing a name no label has offers to create it (Gmail creates the label on first use).
    if (name && !all().some((c) => c.label.toLowerCase() === name.toLowerCase())) {
      hits.push({ group: 'New', label: `Create label “${name}”`, run: () => applyLabel(name, 'add') });
    }
    return hits;
  });
  const show = (e: Event) => {
    opener = document.activeElement;
    const n = document.querySelector('#pane article[data-thrid]') ? 1 : targets().items.length;
    const m = (e as CustomEvent<{ mode?: string }>).detail?.mode ?? '';
    if (m === 'label') {
      const k = subjectCount();
      if (!k) return;
      setAll([]);
      setHint(k === 1 ? 'Label conversation…' : `Label ${k} conversations…`);
      void fetchLabels().then((names) => setAll(names.map((name) => {
        const on = hasLabel(name);
        return { group: 'Labels', label: name, key: on ? '✓' : undefined, run: () => applyLabel(name, on ? 'remove' : 'add') };
      })));
    } else if (m === 'snooze' || m === 'remind') {
      if (!stateCount()) return;
      setAll([]);
      setHint(whenHint(m));
    } else if (m === 'move') {
      if (!n) return;
      setAll(moveCommands);
      setHint(n === 1 ? 'Move conversation to…' : `Move ${n} conversations to…`);
    } else {
      const dev = devEnabled();
      setAll([...(currentThread() ? threadCommands : []), ...(n ? moveCommands : []), ...commands].filter((c) => dev || !c.dev));
      setHint('');
    }
    setMode(m);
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
              placeholder={hint() || 'Type a command or container…'}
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
            <For each={items()} fallback={<li class="none">{mode() === 'label' ? 'Type a label name' : 'No matching commands'}</li>}>
              {(c, i) => (
                <>
                  <Show when={i() === 0 || items()[i() - 1]!.group !== c.group}>
                    <li class="group" aria-hidden="true">{c.group}</li>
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
