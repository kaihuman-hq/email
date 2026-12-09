// v21 merge: the GitHub export dialog is its own chunk, loaded on first use (palette, bulk bar, or the
// return from the sign-in); app.js keeps only these entry points.
import { toast } from './toast';

const load = () => import('./github-export');
const failed = () => toast('Could not load the GitHub export; reload the page');

export function exportToGithub(ids: (string | number)[]): void {
  load().then((m) => m.exportToGithub(ids), failed);
}

export function initGithubExport(): void {
  window.addEventListener('bulk-export-github', (e) => {
    const d = (e as CustomEvent<{ ids?: (string | number)[] }>).detail;
    if (d?.ids?.length) exportToGithub(d.ids);
  });
  if (new URL(location.href).searchParams.has('github')) load().then((m) => m.resumeAfterSignIn(), failed);
}
