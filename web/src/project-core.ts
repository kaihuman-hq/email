// Projects (Gmail labels "Projects/<name>"): pure helpers, tested in project-core.test.ts.
import { rankLabels } from './label-core.ts';

export interface RankedProject { name: string; create: boolean }

/** Picker order (same as labels): exact, prefix, substring, "Create project …" last. */
export const rankProjects = (names: string[], query: string): RankedProject[] => rankLabels(names, query);

export type Check = 'all' | 'some' | 'none';

/** Checked state of one project over the subjects: `all` = every thread has it (Enter removes). */
export function checkState(project: string, subjects: string[][]): Check {
  if (!subjects.length) return 'none';
  const n = subjects.filter((p) => p.includes(project)).length;
  return n === 0 ? 'none' : n === subjects.length ? 'all' : 'some';
}

/** Enter on a project: remove when every subject has it, else add. */
export const toggleOp = (c: Check): 'add' | 'remove' => (c === 'all' ? 'remove' : 'add');

/** Same rules as the server (`projects::valid_name`); returns the reason or ''. */
export function nameError(raw: string, existing: string[]): string {
  const n = raw.trim();
  if (!n) return 'Give the project a name';
  if (n.length > 60) return 'At most 60 characters';
  if (n.includes('/')) return 'No “/” in a project name';
  if (n.startsWith('\\')) return 'A name cannot start with “\\”';
  if (n === '.' || n === '..') return 'That name is not allowed';
  if (existing.some((e) => e.toLowerCase() === n.toLowerCase())) return 'A project with that name exists';
  return '';
}

/** `#projects` / `#projects?p=Acme` -> the project name (null = none given). */
export function parseHash(hash: string): string | null {
  const m = /^#projects(?:\?(.*))?$/.exec(hash);
  if (!m) return null;
  return new URLSearchParams(m[1] ?? '').get('p');
}
export const projectHash = (name?: string): string => (name ? `#projects?p=${encodeURIComponent(name)}` : '#projects');
export const projectUrl = (name?: string): string => (name ? `/projects?p=${encodeURIComponent(name)}` : '/projects');

/** Previous / next project (wraps); `cur` unknown = first / last. */
export function stepProject(names: string[], cur: string, dir: 1 | -1): string | null {
  if (!names.length) return null;
  const i = names.indexOf(cur);
  if (i < 0) return dir === 1 ? names[0]! : names[names.length - 1]!;
  return names[(i + dir + names.length) % names.length]!;
}

export const deleteText = (name: string, threads: number): string =>
  `Delete project ${name}? The Gmail label Projects/${name} is removed from ${threads} ${threads === 1 ? 'conversation' : 'conversations'}. Mail stays.`;

export function toastText(op: 'add' | 'remove', project: string, n: number): string {
  const on = n === 1 ? '' : ` ${n} conversations`;
  return op === 'add' ? `Added${on || ' conversation'} to “${project}”` : `Removed${on || ' conversation'} from “${project}”`;
}

export interface Scope { ids: string[]; group?: string }

/** Form body for `POST /projects/bulk` (stack = `group`, else repeated `ids`). */
export function bulkBody(s: Scope, project: string, op: 'add' | 'remove', create: boolean): URLSearchParams {
  const b = new URLSearchParams({ project, op });
  if (s.group) b.set('group', s.group);
  else for (const id of s.ids) b.append('ids', id);
  if (create) b.set('create', '1');
  return b;
}

/** Form body for `POST /threads/{id}/projects`. */
export function threadBody(project: string, op: 'add' | 'remove', create: boolean): URLSearchParams {
  const b = new URLSearchParams({ project, op });
  if (create) b.set('create', '1');
  return b;
}

/** More subjects than this are not asked one by one for their projects (the picker shows no checks). */
export const CHECK_LIMIT = 40;

/** Compose select: the value that asks for a new project (an option, not a project name). */
export const NEW_VALUE = '\u0000new';
