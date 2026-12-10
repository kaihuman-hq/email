// Projects (Gmail labels "Projects/<name>"): the picker (Shift P, palette, bulk bar) and the
// Projects view (`#projects`). Contract: docs/plans/projects-plan.md, sections 5 and 6.
import htmx from 'htmx.org';
import { toast } from './toast';
import { actionScope, closeReader, goList, refresh, reading } from './islands/actions';
import { clearPicks, cursor, isHead, pickedCount, rows, setCursor, stackOf } from './list';
import { confirmDialog } from './islands/confirm';
import { CHECK_LIMIT, type Check, type Scope, bulkBody, checkState, deleteText, nameError, parseHash, projectUrl, stepProject, threadBody, toastText, toggleOp } from './project-core';
import { tlDay } from './project-tl';

export interface ProjectSummary {
  name: string; label: string; threads: number; unread_threads: number; last_at: number; contacts: number; hue: number | null; editable: boolean;
}

const HDR = { 'HX-Request': 'true', Accept: 'application/json' };

export async function fetchProjects(): Promise<ProjectSummary[]> {
  try {
    const r = await fetch('/projects.json', { headers: { Accept: 'application/json' } });
    return r.ok ? ((await r.json()) as ProjectSummary[]) : [];
  } catch { return []; }
}

// ── Scope: what Shift P / the bulk button / the palette act on ─────────────────

/** Open thread, else picked rows, else the cursor row; a stack head alone = the whole stack (`group`). */
export function projectScope(row?: HTMLElement | null): (Scope & { count: number }) | null {
  const s = actionScope(row);
  if (!s) return null;
  const ids = [...new Set(s.items.map((t) => t.id).filter(Boolean))];
  if (!ids.length) return null;
  const c = row ?? cursor();
  const key = !row && !document.querySelector('#pane article[data-thrid]') && pickedCount() === 0 && c && isHead(c) ? stackOf(c)?.dataset.stack : '';
  return { ids, ...(key ? { group: key } : {}), count: ids.length };
}

/** Projects of each subject thread (empty list per thread when unknown / too many). */
async function projectsOf(ids: string[]): Promise<string[][] | null> {
  if (ids.length > CHECK_LIMIT) return null;
  try {
    return await Promise.all(ids.map(async (id) => {
      const r = await fetch(`/threads/${encodeURIComponent(id)}/projects`, { headers: { Accept: 'application/json' } });
      return r.ok ? ((await r.json()) as { projects: string[] }).projects : [];
    }));
  } catch { return null; }
}

export interface Picker {
  /** Project names, sorted as the server sends them. */
  names: string[];
  count: number;
  /** Projects any subject has (for "Remove from project"). */
  held: string[];
  check: (name: string) => Check;
  /** Add / remove (toggle by state); `create` makes a new project first. */
  pick: (name: string, create?: boolean) => void;
  remove: (name: string) => void;
}

/** Data for the palette's project modes; null when nothing is selected. */
export async function pickerData(): Promise<Picker | null> {
  const scope = projectScope();
  if (!scope) return null;
  const [list, per] = await Promise.all([fetchProjects(), scope.group ? Promise.resolve(null) : projectsOf(scope.ids)]);
  const names = list.map((p) => p.name);
  const subjects = per ?? [];
  const held = [...new Set(subjects.flat())];
  const check = (n: string): Check => (per ? checkState(n, subjects) : 'none');
  return {
    names, count: scope.count, held, check,
    pick: (name, create = false) => void applyProject(scope, name, create ? 'add' : toggleOp(check(name)), create, per ?? undefined),
    remove: (name) => void applyProject(scope, name, 'remove', false, per ?? undefined),
  };
}

/** Add / remove a project on the scope. `per` (projects per thread) limits the request and the undo
 * to the threads whose state really changes. */
export async function applyProject(scope: Scope & { count?: number }, name: string, op: 'add' | 'remove', create: boolean, per?: string[][]): Promise<void> {
  const changed = per ? scope.ids.filter((_, i) => per[i]!.includes(name) !== (op === 'add')) : scope.ids;
  if (!changed.length) { toast(op === 'add' ? 'Already in that project' : 'Not in that project'); return; }
  const use: Scope = scope.group ? scope : { ids: changed };
  const back = op === 'add' ? 'remove' : 'add';
  const post = (s: Scope, o: 'add' | 'remove', mk: boolean) => (s.ids.length === 1 && !s.group
    ? fetch(`/threads/${encodeURIComponent(s.ids[0]!)}/projects`, { method: 'POST', headers: HDR, body: threadBody(name, o, mk) })
    : fetch('/projects/bulk', { method: 'POST', headers: HDR, body: bulkBody(s, name, o, mk) }));
  let r: Response;
  try { r = await post(use, op, create); } catch { toast('That change could not be saved.'); return; }
  if (!r.ok) {
    toast(r.status === 400 ? 'That project name is not allowed' : r.status === 404 ? 'Project not found' : 'That change could not be saved.');
    return;
  }
  clearPicks();
  const done = () => { refresh(); document.dispatchEvent(new CustomEvent('projects-changed')); };
  done();
  toast(toastText(op, name, scope.group ? (scope.count ?? changed.length) : changed.length), () => {
    void post(use, back, false).then(done, done);
    toast('Project change undone');
  });
}

/** `Shift P`: open the picker for the open thread / picked rows / cursor row / stack. */
export function openProjectPicker(): void {
  if (!projectScope()) return;
  window.dispatchEvent(new CustomEvent('open-palette', { detail: { mode: 'project' } }));
}

// ── The Projects view ──────────────────────────────────────────────────────────

const page = (): HTMLElement | null => document.getElementById('projects');
const current = (): string => page()?.dataset.project ?? '';
const typing = (t: EventTarget | null): boolean => {
  const el = t as HTMLElement | null;
  return !!el && (/^(INPUT|TEXTAREA|SELECT)$/.test(el.tagName) || el.isContentEditable);
};
const names = (): string[] => [...document.querySelectorAll<HTMLElement>('#projects .proj-list li[data-project]')].map((l) => l.dataset.project!);

export const openProject = (name?: string): void => { closeReader(); goList(projectUrl(name)); };

/** Marks the shown project (aria-selected is cleared by the list's own listbox code). */
function paintCurrent(): void {
  const cur = current();
  document.querySelectorAll<HTMLElement>('#projects .proj-list li[data-project]').forEach((l) => l.classList.toggle('current', l.dataset.project === cur));
}

function tab(which: 'mail' | 'people'): void {
  const p = page();
  if (!p) return;
  p.dataset.tab = which;
  p.querySelector<HTMLElement>('.proj-mail')?.toggleAttribute('hidden', which !== 'mail');
  p.querySelector<HTMLElement>('.proj-people')?.toggleAttribute('hidden', which !== 'people');
  p.querySelectorAll<HTMLElement>('[data-proj-tab]').forEach((b) => b.setAttribute('aria-pressed', String(b.dataset.projTab === which)));
}

/** Text dialog (new / rename): validates as the server does, shows server errors inline. */
export function nameDialog(title: string, ok: string, value: string, existing: string[], submit: (name: string) => Promise<string>): void {
  const dlg = document.createElement('dialog');
  dlg.className = 'confirm-all proj-dialog';
  const h = Object.assign(document.createElement('p'), { textContent: title });
  const input = Object.assign(document.createElement('input'), { type: 'text', value, maxLength: 60, className: 'proj-name-input' });
  input.setAttribute('aria-label', title);
  const err = Object.assign(document.createElement('p'), { className: 'proj-err', role: 'alert' });
  const cancel = Object.assign(document.createElement('button'), { type: 'button', className: 'btn', textContent: 'Cancel' });
  const go = Object.assign(document.createElement('button'), { type: 'button', className: 'btn btn-primary', textContent: ok });
  const foot = Object.assign(document.createElement('div'), { className: 'confirm-foot' });
  foot.append(cancel, go);
  dlg.append(h, input, err, foot);
  document.body.append(dlg);
  const end = () => { dlg.close(); dlg.remove(); };
  const run = async () => {
    const n = input.value.trim();
    const bad = nameError(n, n.toLowerCase() === value.toLowerCase() && value ? existing.filter((e) => e.toLowerCase() !== value.toLowerCase()) : existing);
    if (bad) { err.textContent = bad; return; }
    go.disabled = true;
    const msg = await submit(n);
    go.disabled = false;
    if (msg) err.textContent = msg; else end();
  };
  cancel.onclick = end;
  go.onclick = () => void run();
  input.addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); void run(); } });
  dlg.addEventListener('cancel', (e) => { e.preventDefault(); end(); });
  dlg.showModal();
  input.focus();
  input.select();
}

const errText = (r: Response): string => (r.status === 409 ? 'A project with that name exists' : r.status === 400 ? 'That name is not allowed' : r.status === 404 ? 'Project not found' : 'That change could not be saved.');

export function newProject(): void {
  nameDialog('New project', 'Create', '', names(), async (name) => {
    const r = await fetch('/projects', { method: 'POST', headers: HDR, body: new URLSearchParams({ name }) }).catch(() => null);
    if (!r?.ok) return r ? errText(r) : 'That change could not be saved.';
    openProject(name);
    return '';
  });
}

export function renameProject(): void {
  const p = page();
  const from = current();
  const side = p?.querySelector<HTMLElement>(`.proj-list li[data-project="${CSS.escape(from)}"]`);
  if (!p || !from || side?.dataset.editable === 'false') return;
  nameDialog(`Rename project ${from}`, 'Rename', from, names(), async (to) => {
    if (to === from) return '';
    const r = await fetch('/projects/rename', { method: 'POST', headers: HDR, body: new URLSearchParams({ from, to }) }).catch(() => null);
    if (!r?.ok) return r ? errText(r) : 'That change could not be saved.';
    refresh();
    openProject(to);
    return '';
  });
}

export async function deleteProject(): Promise<void> {
  const name = current();
  const side = page()?.querySelector<HTMLElement>(`.proj-list li[data-project="${CSS.escape(name)}"]`);
  if (!name || side?.dataset.editable === 'false') return;
  const n = Number(side?.dataset.threads ?? 0);
  if (!(await confirmDialog(deleteText(name, n), 'Delete project', true))) return;
  const r = await fetch('/projects/delete', { method: 'POST', headers: HDR, body: new URLSearchParams({ name, confirm: name }) }).catch(() => null);
  if (!r?.ok) { toast('That change could not be saved.'); return; }
  toast(`Project ${name} deleted`);
  refresh();
  openProject();
}

function onKey(e: KeyboardEvent): void {
  if (!page() || e.ctrlKey || e.metaKey || e.altKey || typing(e.target) || reading() || document.querySelector('dialog[open]')) return;
  if (e.key === '[' || e.key === ']') {
    const next = stepProject(names(), current(), e.key === ']' ? 1 : -1);
    if (next && next !== current()) { e.preventDefault(); e.stopPropagation(); openProject(next); }
  } else if (e.key === 'R' && e.shiftKey) {
    e.preventDefault();
    e.stopPropagation();
    renameProject();
  }
}

function onClick(e: MouseEvent): void {
  const el = e.target as Element;
  const side = el.closest<HTMLAnchorElement>('#projects .proj-list a');
  if (side) {
    e.preventDefault();
    e.stopPropagation();
    openProject(side.closest<HTMLElement>('li')?.dataset.project);
    return;
  }
  const t = el.closest<HTMLElement>('#projects [data-proj-tab]');
  if (t) { e.preventDefault(); tab(t.dataset.projTab === 'people' ? 'people' : 'mail'); return; }
  const a = el.closest<HTMLElement>('#projects [data-proj-act]');
  if (a) {
    e.preventDefault();
    if (a.hasAttribute('disabled')) return;
    if (a.dataset.projAct === 'new') newProject();
    else if (a.dataset.projAct === 'rename') renameProject();
    else if (a.dataset.projAct === 'delete') void deleteProject();
    return;
  }
  // Header chips of a thread: open that project.
  const chip = el.closest<HTMLElement>('.chip-project[data-project]');
  if (chip && !chip.closest('#projects')) {
    e.preventDefault();
    e.stopPropagation();
    openProject(chip.dataset.project);
  }
}

/** Sent timeline dates in local time (`time[data-tl]`; not `data-ts`, whose relative text is too long here). */
function localizeTimeline(): void {
  const now = new Date();
  page()?.querySelectorAll<HTMLTimeElement>('.proj-tl time[data-tl]').forEach((t) => {
    const ts = Number(t.dataset.tl);
    if (!Number.isFinite(ts)) return;
    t.textContent = tlDay(ts, now);
    t.title = new Date(ts * 1000).toLocaleString();
  });
}

/** Keeps the cursor in the project's mail rows: their swap targets `.proj-mail`, not `#list`. */
function onSwap(e: Event): void {
  const t = (e as CustomEvent).detail?.target as Element | undefined;
  if (!t || !page()) return;
  if (t.id === 'list') { paintCurrent(); tab('mail'); localizeTimeline(); }
  else if (t.classList?.contains('proj-mail') && !cursor()) { const r = rows(); if (r[0]) setCursor(r[0]); }
}

let started = false;
export function initProjects(): void {
  if (started) return;
  started = true;
  document.addEventListener('keydown', onKey, true);
  document.addEventListener('click', onClick, true);
  document.body.addEventListener('htmx:afterSwap', onSwap);
  // A project changed by an action (picker, bulk): the open page's mail rows and counts reload.
  document.addEventListener('projects-changed', () => {
    const m = page()?.querySelector<HTMLElement>('.proj-mail');
    const url = m?.getAttribute('hx-get');
    if (m && url) void htmx.ajax('get', url, m).catch(() => undefined);
  });
  paintCurrent();
  localizeTimeline();
}

export { parseHash };
