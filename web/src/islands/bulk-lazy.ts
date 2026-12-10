// Eager stubs for islands/bulk.ts (a chunk since the progress system, to keep app.js in budget):
// each call loads the chunk once; it is preloaded after the first list.
import type * as Bulk from './bulk';

let mod: Promise<typeof Bulk> | undefined;
export const loadBulk = (): Promise<typeof Bulk> => (mod ??= import('./bulk'));
type Row = HTMLElement | null | undefined;
export const bulkAll = (a: 'done' | 'trash'): Promise<void> => loadBulk().then((m) => m.bulkAll(a));
export const markRead = (read: boolean, row?: Row): void => void loadBulk().then((m) => m.markRead(read, row));
export const reportSpam = (row?: Row): void => void loadBulk().then((m) => m.reportSpam(row));
export const exportSelected = (row?: Row): void => void loadBulk().then((m) => m.exportSelected(row));
export const exportSelectedToGithub = (row?: Row): void => void loadBulk().then((m) => m.exportSelectedToGithub(row));
