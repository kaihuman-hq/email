// Eager stubs for islands/delete-after.ts (a chunk): each call loads it once.
import type * as M from './delete-after';
import { actionScope } from './actions';

let mod: Promise<typeof M> | undefined;
const load = (): Promise<typeof M> => (mod ??= import('./delete-after'));
type Row = HTMLElement | null | undefined;
/** `days` omitted: asks (presets + custom). */
export const deleteIn = (days?: number, row?: Row): void => void load().then((m) => m.deleteIn(days, row));
export const cancelDelete = (row?: Row): void => void load().then((m) => m.cancelDelete(row));
/** True when the open thread or a row in scope carries `data-delete-on`. */
export const hasScheduled = (): boolean => {
  const art = document.querySelector<HTMLElement>('#pane article[data-thrid]');
  return art ? !!art.dataset.deleteOn : !!actionScope()?.rows.some((r) => !!(r.dataset.deleteOn || r.querySelector('[data-delete-on]')));
};
