import { rankLabels } from '../label-core';
import { rankProjects } from '../project-core';
import { For, createMemo, createSignal, onCleanup, onMount, Show } from 'solid-js';
import { defineIsland } from '@cascivo/solid';
import htmx from 'htmx.org';
import { GOTO, applyLabel, archive, closeReader, compose, currentThread, devEnabled, fetchLabels, goDev, goList, hasLabel, kaihuman, moveContext, moveTo, moveToDev, reply, sendersRules, stackContext, subjectCount, toggleNeeds, trash, undo } from './actions';
import { ALWAYS_TARGETS, MOVE_TARGETS } from './move-targets';
import { clearPicks, cursor, pickAll, pickRead, targets } from '../list';
import { cancelDelete, deleteIn, hasScheduled } from './delete-after-lazy';
import { bulkAll, exportSelected, exportSelectedToGithub, markRead, reportSpam } from './bulk';
import { stateCount, stateThreadCommands, stateViews, whenHint, whenItems } from './state';
import { loadVisibleImages } from '../images';
import { toggleHelp, togglePreview } from '../view';
import { enterZen, toggleZen } from '../zen';
import { toggleTheme } from '../theme';
import { toggleRail } from '../rail';
import { toggleNotifications } from '../notify';
import { exportContacts, exportThreads, exportView } from '../export';
import { exportToGithub } from '../github-lazy';
import { draftUrl, newDrafts, rowLabel } from '../drafts-list-core';
import { openScheduled, openSnippets, unsubscribe } from './compose-extra';
import { openIdentities, openSignatures } from './signature';
import { ruleFromMail, ruleThread } from './rule-from-mail';
import { searchFrom, searchOp, searchSort } from '../search';
import { instantIntro } from './intro';
import { deleteAllProposed, keepCursor } from '../proposals';
import { calendarCommand } from '../calendar/view';
import { answerCursor, toggleSet } from './rsvp-rows';
import { toast } from '../toast';
import { keyOf, shown } from '../keymap';
import { type Picker, newProject, openProject, pickerData, projectScope } from '../projects';

interface Cmd {
  group: string;
  label: string;
  key?: string;
  /** Id in keymap.json: the hint comes from the table (follows the user's remap). */
  id?: string;
  /** One-line helper shown after the label (move picker). */
  desc?: string;
  /** Shown but not runnable (the container the conversation is already in). */
  disabled?: boolean;
  run: () => void;
  /** Variant for "always from this sender" (Tab / Shift+Enter in the move picker). */
  runAlways?: () => void;
  dev?: boolean;
  /** Hidden unless this returns true (checked each time the list is built). */
  when?: () => boolean;
}

const CONTAINERS: [string, string][] = [
  ['screener', 'Screener'],
  ['needs-answer', 'Needs answer'],
  ['waiting', 'Waiting'],
  ['feed', 'Feed'],
  ['paper-trail', 'Records'],
  ['done', 'Done'],
];
// KEYMAP notation: state.ts still names Shift keys as a bare capital ('M', 'H'); show 'Shift M'.
const shift = (c: Cmd): Cmd => (c.key && /^[A-Z]$/.test(c.key) ? { ...c, key: `Shift ${c.key}` } : c);
const GO_KEYS: Record<string, string> = Object.fromEntries(Object.entries(GOTO).map(([k, url]) => [url, `g ${k}`]));
const commands: Cmd[] = [
  { group: 'Actions', label: 'Compose new message', id: 'compose', run: compose },
  { group: 'Actions', label: 'Drafts…', run: () => window.dispatchEvent(new CustomEvent('open-palette', { detail: { mode: 'drafts' } })) },
  { group: 'Actions', label: 'Agent drafts…', run: () => window.dispatchEvent(new CustomEvent('open-palette', { detail: { mode: 'agent-drafts' } })) },
  { group: 'Actions', label: 'Search mail', key: '/', run: () => document.getElementById('q')?.focus() },
  { group: 'Search', label: 'Sort results: newest first', run: () => searchSort('Newest') },
  { group: 'Search', label: 'Sort results: oldest first', run: () => searchSort('Oldest') },
  { group: 'Search', label: 'Sort results: relevance', run: () => searchSort('Relevance') },
  { group: 'Search', label: 'Filter results: unread (is:unread)', key: 'f u', run: () => searchOp('unread', 'is:unread') },
  { group: 'Search', label: 'Filter results: attachments (has:attachment)', key: 'f a', run: () => searchOp('attach', 'has:attachment') },
  { group: 'Search', label: 'Filter results: from me (from:me)', key: 'f m', run: () => searchOp('me', 'from:me') },
  { group: 'Search', label: 'Filter results: last 7 days', key: 'f 7', run: () => searchOp('7d', 'newer_than:7d') },
  { group: 'Search', label: 'Filter results: last 30 days', key: 'f 3', run: () => searchOp('30d', 'newer_than:30d') },
  { group: 'Search', label: 'Search in trash and spam too (in:anywhere)', run: () => searchOp('-', 'in:anywhere') },
  { group: 'Actions', label: 'Rules', run: sendersRules },
  { group: 'Actions', label: 'Snippets', run: openSnippets },
  { group: 'Actions', label: 'Signatures', run: openSignatures },
  { group: 'Actions', label: 'Sending addresses', run: openIdentities },
  { group: 'Actions', label: 'Settings', key: 'g p', run: () => goList('/settings') },
  { group: 'Actions', label: 'Security', key: 'g ,', run: () => location.assign('/security') },
  { group: 'Actions', label: 'Agent access help', run: () => location.assign('/security/agents/help') },
  { group: 'Actions', label: 'Log out', run: () => void fetch('/logout', { method: 'POST' }).finally(() => location.assign('/login')) },
  { group: 'Go to', label: 'Home (mail per day, report, rules at work)', key: 'g b', run: () => goList('/home') },
  { group: 'Go to', label: 'Today (agenda, due, waiting)', key: 'g h', run: () => goList('/today') },
  { group: 'Go to', label: 'Overview (four lists at once)', key: 'g o', run: () => goList('/overview') },
  { group: 'Go to', label: 'Categories (sender categories)', key: 'g c', run: () => goList('/categories') },
  { group: 'Go to', label: 'Projects', key: 'g j', run: () => goList('/projects') },
  { group: 'Go to', label: 'Go to project…', run: () => openMode('goto-project') },
  { group: 'Actions', label: 'New project', run: newProject },
  { group: 'Actions', label: 'Set project… (composer)', run: () => document.querySelector<HTMLSelectElement>('#compose-project')?.focus() },
  { group: 'Go to', label: 'Calendar', key: 'g k', run: () => goList('/calendar') },
  { group: 'Calendar', label: 'New event', key: 'c', run: () => calendarCommand('new') },
  { group: 'Calendar', label: 'Quick add event', key: 'q', run: () => calendarCommand('quick') },
  { group: 'Calendar', label: 'Today', key: 't', run: () => calendarCommand('today') },
  { group: 'Calendar', label: 'Day view', key: 'd', run: () => calendarCommand('day') },
  { group: 'Calendar', label: 'Week view', key: 'w', run: () => calendarCommand('week') },
  { group: 'Calendar', label: 'Month view', key: 'm', run: () => calendarCommand('month') },
  { group: 'Calendar', label: 'Refresh from Google', key: 'r', run: () => calendarCommand('refresh') },
  { group: 'Calendar', label: 'Connect Google Calendar', run: () => calendarCommand('connect') },
  { group: 'Calendar', label: 'Disconnect Google Calendar', run: () => calendarCommand('disconnect') },
  { group: 'Go to', label: 'Inbox zero streak', key: 'g y', run: () => goList('/zero') },
  { group: 'Actions', label: 'Toggle inbox-zero game', run: () => { void fetch('/zero/pref', { method: 'POST', headers: { 'Content-Type': 'application/x-www-form-urlencoded', 'HX-Request': 'true' }, body: 'on=toggle' }).then(() => location.reload()); } },
  { group: 'Go to', label: 'Needs you', key: 'g n', run: () => goList('/view/needs-action') },
  { group: 'Go to', label: 'Dev', key: 'g d', dev: true, run: goDev },
  { group: 'Go to', label: 'Spam', run: () => { closeReader(); void htmx.ajax('get', '/spam', '#list'); } },
  { group: 'Actions', label: 'Undo last move', id: 'undo', run: undo },
  { group: 'Export', label: 'Export current view (Markdown zip)', run: () => exportView('zip') },
  { group: 'Export', label: 'Export current view (Markdown combined)', run: () => exportView('combined') },
  { group: 'Export', label: 'Export senders CSV', run: () => exportContacts('senders') },
  { group: 'Export', label: 'Export recipients CSV', run: () => exportContacts('recipients') },
  { group: 'Export', label: 'Export all contacts CSV', run: () => exportContacts('all') },
  { group: 'Go to', label: 'Scheduled', run: openScheduled },
  ...stateViews.map(shift),
  { group: 'Actions', label: 'Select all in list', key: '* a', run: () => pickAll() },
  { group: 'Actions', label: 'Select none', key: '* n', run: () => { clearPicks(); } },
  { group: 'Actions', label: 'Select read', key: '* r', run: () => pickRead(true) },
  { group: 'Actions', label: 'Select unread', key: '* u', run: () => pickRead(false) },
  { group: 'Go to', label: 'Label…', key: 'g l', run: () => window.dispatchEvent(new CustomEvent('open-palette', { detail: { mode: 'goto-label' } })) },
  { group: 'Actions', label: 'Instant intro (reply all, introducer to Bcc)', key: 'Ctrl/⌘ Shift I', run: () => { instantIntro(); } },
  { group: 'Actions', label: 'Done all in this list…', run: () => void bulkAll('done') },
  { group: 'Actions', label: 'Delete all in this list…', run: () => void bulkAll('trash') },
  { group: 'Actions', label: 'Delete all proposed…', key: 'Shift D', run: () => void deleteAllProposed() },
  { group: 'Actions', label: 'Keep this mail (not to be deleted)', id: 'keep', run: () => keepCursor() },
  { group: 'Calendar', label: 'Accept invite', key: 'Shift Y', run: () => { if (!answerCursor('accepted')) toast('No invite on this row'); } },
  { group: 'Calendar', label: 'Maybe (invite)', key: 'Shift T', run: () => { if (!answerCursor('tentative')) toast('No invite on this row'); } },
  { group: 'Calendar', label: 'Decline invite', key: 'Shift N', run: () => { if (!answerCursor('declined')) toast('No invite on this row'); } },
  { group: 'Calendar', label: 'Toggle calendar / mail actions on the row', key: 'Shift C', run: () => { if (!toggleSet(cursor())) toast('No invite on this row'); } },
  { group: 'Go to', label: 'To be deleted (delete proposals)', key: 'g x', run: () => goList('/view/proposed') },
  { group: 'View', label: 'Load remote images', id: 'images', run: loadVisibleImages },
  { group: 'View', label: 'Toggle preview pane', id: 'preview', run: togglePreview },
  { group: 'View', label: 'Zen mode: this list', key: 'Shift Z', run: toggleZen },
  { group: 'View', label: 'Zen mode: everything but Done', key: 'g z', run: () => enterZen(true) },
  { group: 'View', label: 'Toggle agenda sidebar', run: toggleRail },
  { group: 'View', label: 'Toggle light / dark theme', run: toggleTheme },
  { group: 'View', label: 'Toggle desktop notifications', run: () => void toggleNotifications() },
  { group: 'View', label: 'Keyboard shortcuts', key: '?', run: toggleHelp },
  ...CONTAINERS.map(([c, name]) => ({
    group: 'Go to',
    label: name,
    key: GO_KEYS[`/containers/${c}`],
    run: () => goList(`/containers/${c}`),
  })),
];
// Move targets in the command palette (the `m` picker builds its own list: digits, helper
// text, current container).
const GLOBAL_KEYS: Record<string, string> = { done: 'e', waiting: 'w', todo: 't' };
const moveCommands: Cmd[] = MOVE_TARGETS.map((t) => ({ group: 'Move to', label: t.name, key: GLOBAL_KEYS[t.value], run: () => moveTo(t.value) }));
function movePicker(current: string, canAlways: boolean): Cmd[] {
  return MOVE_TARGETS.map((t, i) => ({
    group: 'Move to',
    label: t.name,
    key: String(i + 1),
    desc: t.value === current ? 'Current' : t.desc,
    disabled: t.value === current,
    run: () => moveTo(t.value),
    runAlways: canAlways && ALWAYS_TARGETS.has(t.value) ? () => moveTo(t.value, null, true) : undefined,
  }));
}
// Applies to the same targets as the move commands (open thread, picked rows, cursor, stack).
const deleteCommand: Cmd = { group: 'Conversation', label: 'Delete', id: 'delete', run: () => trash() }; // a stack head: the whole stack
const openMode = (mode: string) => window.dispatchEvent(new CustomEvent('open-palette', { detail: { mode } }));
const bulkCommands: Cmd[] = [
  deleteCommand,
  { group: 'Conversation', label: 'Add to project…', id: 'project', run: () => openMode('project') },
  { group: 'Conversation', label: 'Remove from project…', run: () => openMode('project-remove') },
  { group: 'Conversation', label: 'Report spam', id: 'spam', run: () => reportSpam() },
  ...[[14, '2 weeks'], [30, '1 month'], [182, '6 months'], [365, '1 year']].map(([d, l]): Cmd => ({ group: 'Conversation', label: `Delete in ${l}`, run: () => deleteIn(d as number) })),
  { group: 'Conversation', label: 'Delete in… (custom)', run: () => deleteIn() },
  { group: 'Conversation', label: 'Cancel scheduled delete', when: hasScheduled, run: () => cancelDelete() },
  { group: 'Conversation', label: 'Mark read', key: 'Shift I', run: () => markRead(true) },
  { group: 'Conversation', label: 'Mark unread', key: 'Shift U', run: () => markRead(false) },
  { group: 'Conversation', label: 'Export selected', run: () => exportSelected() },
  { group: 'Conversation', label: 'Export selected to GitHub…', run: () => exportSelectedToGithub() },
];
const ruleCommand: Cmd = { group: 'Conversation', label: 'Create rule from this email', id: 'rule-from-mail', run: ruleFromMail };
const threadCommands: Cmd[] = [
  ruleCommand,
  { group: 'Conversation', label: 'Reply', id: 'reply', run: () => reply() },
  { group: 'Conversation', label: 'Reply all', id: 'reply-all', run: () => reply('all') },
  { group: 'Conversation', label: 'Forward', key: 'Shift F', run: () => reply('forward') },
  { group: 'Conversation', label: 'Label…', id: 'label', run: () => window.dispatchEvent(new CustomEvent('open-palette', { detail: { mode: 'label' } })) },
  { group: 'Conversation', label: 'Flag or unflag “needs you”', id: 'needs-you', run: toggleNeeds },
  { group: 'Conversation', label: 'Move to Dev', dev: true, run: moveToDev },
  { group: 'Conversation', label: 'Todo in kaihuman', id: 'kaihuman', run: kaihuman },
  { group: 'Conversation', label: 'All mail from this sender', run: () => searchFrom(document.querySelector<HTMLElement>('#pane article[data-thrid]')?.dataset.from ?? currentRowFrom()) },
  { group: 'Export', label: 'Export this conversation (Markdown)', run: () => { const t = currentThread(); if (t) exportThreads([t.id], 'combined'); } },
  { group: 'Export', label: 'Export this conversation to GitHub…', run: () => { const t = currentThread(); if (t) exportToGithub([t.id]); } },
  ...stateThreadCommands.map(shift),
  { group: 'Conversation', label: 'Unsubscribe', key: 'Shift O', run: () => void unsubscribe() },
];

/** Key hint of a command: by id from the table, else the literal (remap applied outside Calendar). */
const keyHint = (c: Cmd): string | undefined => (c.id ? keyOf(c.id) : c.key && c.group !== 'Calendar' ? shown(c.key) : c.key);

const currentRowFrom = (): string => cursor()?.dataset.from ?? '';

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
  const [always, setAlways] = createSignal(false);
  const [alwaysWho, setAlwaysWho] = createSignal('');
  // Labels arrive async: no "Create" row before they did (Enter would create a stray "Fin").
  const [labelsReady, setLabelsReady] = createSignal(true);
  const [picker, setPicker] = createSignal<Picker | null>(null);
  const items = createMemo(() => {
    if (mode() === 'snooze' || mode() === 'remind') return whenItems(mode(), q());
    if (mode() === 'project') {
      // Same order as labels (project-core.ts); "Create project" last, first only with no match.
      const byName = new Map(all().map((c) => [c.label, c]));
      return rankProjects([...byName.keys()], q()).filter((r) => !r.create || labelsReady()).map((r) => r.create
        ? { group: 'New', label: `Create project “${r.name}”`, run: () => picker()?.pick(r.name, true) }
        : byName.get(r.name)!);
    }
    if (mode() !== 'label') return all().filter((c) => fuzzy(q(), `${c.group} ${c.label}`));
    // Exact > prefix > substring, "Create label" last (first only with no match): `label-core.ts`.
    const byName = new Map(all().map((c) => [c.label, c]));
    return rankLabels([...byName.keys()], q()).filter((r) => !r.create || labelsReady()).map((r) => r.create
      ? { group: 'New', label: `Create label “${r.name}”`, run: () => applyLabel(r.name, 'add') }
      : byName.get(r.name)!);
  });
  const defaults = (n: number): Cmd[] => {
    const dev = devEnabled();
    return [...(currentThread() ? threadCommands : ruleThread() ? [ruleCommand] : []), ...(n ? [...bulkCommands, ...moveCommands] : []), ...commands].filter((c) => (dev || !c.dev) && (!c.when || c.when()));
  };
  const show = (e: Event) => {
    opener = document.activeElement;
    const n = document.querySelector('#pane article[data-thrid]') ? 1 : targets().items.length;
    const m = (e as CustomEvent<{ mode?: string }>).detail?.mode ?? '';
    if (m === 'label') {
      const k = subjectCount();
      if (!k) return;
      setAll([]);
      setLabelsReady(false);
      setHint(k === 1 ? 'Label conversation…' : `Label ${k} conversations…`);
      void fetchLabels().then((names) => setAll(names.map((name) => {
        const on = hasLabel(name);
        return { group: 'Labels', label: name, desc: on ? 'applied' : undefined, key: on ? '✓' : undefined, run: () => applyLabel(name, on ? 'remove' : 'add') };
      }))).finally(() => { setLabelsReady(true); setSel(0); });
    } else if (m === 'project' || m === 'project-remove') {
      const k = projectScope()?.count ?? 0;
      if (!k) return;
      setAll([]);
      setPicker(null);
      setLabelsReady(false);
      const rm = m === 'project-remove';
      setHint(rm ? 'Remove from project…' : k === 1 ? 'Add conversation to project…' : `Add ${k} conversations to project…`);
      void pickerData().then((p) => {
        if (!p) return;
        setPicker(p);
        setAll((rm ? p.held : p.names).map((name) => {
          const c = p.check(name);
          return { group: 'Projects', label: name, desc: c === 'all' ? 'in project' : c === 'some' ? 'some' : undefined, key: c === 'all' ? '✓' : c === 'some' ? '–' : undefined, run: () => (rm ? p.remove(name) : p.pick(name)) };
        }));
      }).finally(() => { setLabelsReady(true); setSel(0); });
    } else if (m === 'goto-project') {
      setAll([]);
      setHint('Go to project…');
      void import('../projects').then(({ fetchProjects }) => fetchProjects()).then((ps) => setAll(ps.map((p) => ({ group: 'Projects', label: p.name, desc: `${p.threads}`, run: () => openProject(p.name) }))));
    } else if (m === 'goto-label') {
      setAll([]);
      setHint('Go to label…');
      void fetchLabels().then((names) => setAll(names.map((name) => ({ group: 'Labels', label: name, run: () => goList(`/view/label?label=${encodeURIComponent(name)}`) }))));
    } else if (m === 'drafts' || m === 'agent-drafts') {
      setAll([]);
      setHint(m === 'drafts' ? 'Open a draft…' : 'Open an agent draft…');
      void fetch('/drafts', { headers: { accept: 'application/json' } })
        .then((r) => (r.status === 200 ? r.json() : []))
        .then((rows) => setAll(newDrafts(rows).filter((d) => m === 'drafts' || d.origin === 'agent').map((d) => ({ group: d.origin === 'agent' ? 'Agent drafts' : 'Drafts', ...rowLabel(d), run: () => void htmx.ajax('get', draftUrl(d.key), '#pane') }))))
        .catch(() => setAll([]));
    } else if (m === 'snooze' || m === 'remind') {
      if (!stateCount()) return;
      setAll([]);
      setHint(whenHint(m));
    } else if (m === 'move') {
      if (!n) return;
      const stack = stackContext();
      const ctx = stack ? { current: stack.current, senders: [] as string[] } : moveContext();
      setAlwaysWho(ctx.senders.length === 1 ? ctx.senders[0]! : ctx.senders.length ? `${ctx.senders.length} senders` : '');
      setAll(movePicker(ctx.current, ctx.senders.length > 0));
      setHint(stack ? `Move ${stack.name} to…` : n === 1 ? 'Move conversation to…' : `Move ${n} conversations to…`);
    } else {
      setAll(defaults(n));
      setHint('');
    }
    setMode(m);
    setAlways(false);
    setQ('');
    setSel(Math.max(0, all().findIndex((c) => !c.disabled)));
    setOpen(true);
    queueMicrotask(() => input?.focus());
  };
  const close = () => {
    setOpen(false);
    if (opener instanceof HTMLElement) opener.focus();
  };
  const run = (c?: Cmd, alw = false) => {
    if (!c || c.disabled) return;
    close();
    (alw && c.runAlways ? c.runAlways : c.run)();
  };
  const go = (d: number) => {
    const n = items().length;
    if (!n) return;
    setSel((s) => (s + d + n) % n);
    list?.querySelector('.active')?.scrollIntoView({ block: 'nearest' });
  };
  onMount(() => {
    // The rows of the plain palette are built once while idle (hidden), so the first Ctrl K reuses
    // them like any later one (`For` keeps rows by command).
    const idle = (f: () => void) => ('requestIdleCallback' in window ? requestIdleCallback(f, { timeout: 4000 }) : setTimeout(f, 500));
    idle(() => { if (!open()) setAll([...bulkCommands, ...moveCommands, ...commands]); }); // all rows of a usual first open, unfiltered
    window.addEventListener('open-palette', show);
    onCleanup(() => window.removeEventListener('open-palette', show));
  });
  const onKey = (e: KeyboardEvent) => {
    if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); close(); }
    else if (e.key === 'ArrowDown') { e.preventDefault(); go(1); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); go(-1); }
    else if (e.key === 'Enter') { e.preventDefault(); run(items()[sel()], e.shiftKey || always()); }
    else if (mode() === 'move' && /^[1-6]$/.test(e.key)) { e.preventDefault(); run(all()[Number(e.key) - 1], always()); }
    else if (mode() === 'move' && e.key === 'Tab' && alwaysWho()) { e.preventDefault(); setAlways((a) => !a); }
  };
  // Stays mounted while closed (hidden): reopening reuses the rows instead of building ~130 again,
  // which was most of Ctrl K (cleanup round).
  return (
    <>
      <div class="palette-backdrop" hidden={!open()} onClick={close}>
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
            <For each={items()} fallback={<li class="none">{mode() === 'label' ? 'Type a label name' : mode() === 'project' ? 'Type a project name' : 'No matching commands'}</li>}>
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
                    aria-disabled={c.disabled ? 'true' : undefined}
                    classList={{ active: i() === sel() }}
                    onMouseMove={() => setSel(i())}
                    onClick={(e) => run(c, e.shiftKey || always())}
                  >
                    <span>{c.label}<Show when={c.desc}><small class="desc">{c.desc}</small></Show></span>
                    <Show when={always() && c.runAlways && !c.disabled}><small class="always">+ always</small></Show>
                    <Show when={keyHint(c)}><kbd>{keyHint(c)}</kbd></Show>
                  </li>
                </>
              )}
            </For>
          </ul>
          <Show
            when={mode() === 'move'}
            fallback={<div class="palette-foot"><span><kbd>↑</kbd> <kbd>↓</kbd> move</span><span><kbd>↵</kbd> {mode() === 'label' || mode() === 'project' ? 'toggle' : 'run'}</span><span><kbd>Esc</kbd> close</span></div>}
          >
            <div class="palette-foot">
              <span><kbd>1</kbd>–<kbd>6</kbd> pick</span>
              <span><kbd>↵</kbd> move</span>
              <Show when={alwaysWho()}>
                <span classList={{ on: always() }} title="Also send future mail from this sender there (Needs answer, Feed, Records)">
                  <kbd>Tab</kbd> {always() ? '✓ ' : ''}always for {alwaysWho()}
                </span>
                <span><kbd>⇧↵</kbd> move + always</span>
              </Show>
            </div>
          </Show>
        </div>
      </div>
    </>
  );
}

const mount = defineIsland(Palette);
export const palette = (el: HTMLElement): void => mount(el);
