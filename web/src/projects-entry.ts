// Eager shim for Projects: the real code (`projects.ts`: picker, view, dialogs) is a chunk that
// loads when Shift P / the bulk button is used, or when a Projects view or project chip is on the
// page. The styles are small and stay eager (chips show before the chunk arrives).
import './projects.css';

let loaded: Promise<typeof import('./projects')> | null = null;
const load = (): Promise<typeof import('./projects')> => (loaded ??= import('./projects'));

/** `Shift P`, the toolbar / bulk-bar button: open the picker for the current selection. */
export const openProjectPicker = (): void => void load().then((m) => m.openProjectPicker(), () => undefined);

/** Loads the chunk once the page holds a Projects view or a project chip. */
export function initProjects(): void {
  const check = () => {
    if (document.getElementById('projects') || document.querySelector('.chip-project')) void load().then((m) => m.initProjects(), () => undefined);
  };
  document.body.addEventListener('htmx:afterSwap', check);
  check();
}
