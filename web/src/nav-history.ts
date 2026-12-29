// native-feel P1: Back / Forward (keys, mouse buttons, trackpad swipe) move through views and open
// threads instead of leaving the app. A view change pushes its hash; an open thread pushes an entry
// `{ pane: id }` on the same URL, and moving to another thread in the reader replaces it. Closing the
// reader in the app steps back over that entry, so history holds no dead steps; anything pushed
// while that step is under way waits for it (a `back()` is async and would undo the push).

export interface PaneState { pane?: string }

let stepping = false;
const waiting: (() => void)[] = [];
const run = (f: () => void): void => { if (stepping) waiting.push(f); else f(); };
const st = (): PaneState => (history.state ?? {}) as PaneState;

/** The thread the current entry shows, if any. */
export const paneInHistory = (): string | undefined => st().pane;

/** A view's hash: a new entry for a view change, else the current one is rewritten. */
export function viewHash(hash: string, isNew: boolean): void {
  run(() => {
    if (hash === location.hash) return;
    const url = location.pathname + location.search + hash;
    if (isNew) history.pushState(null, '', url);
    else history.replaceState(history.state, '', url);
  });
}

/** A thread is on screen. */
export function paneShown(id: string): void {
  run(() => {
    const cur = st().pane;
    if (cur === id) return;
    if (cur) history.replaceState({ ...st(), pane: id }, '');
    else history.pushState({ pane: id }, '');
  });
}

/** The reader closed in the app: drop its entry. */
export function paneClosed(): void {
  if (stepping || !st().pane) return;
  stepping = true;
  history.back();
  // Safety: if no popstate comes (the entry vanished), do not hold pushes forever.
  setTimeout(() => { if (stepping) ownStep(); }, 600);
}

/** Call first in the popstate handler: true when the event is the app's own step back. */
export function ownStep(): boolean {
  if (!stepping) return false;
  stepping = false;
  waiting.splice(0).forEach((f) => f());
  return true;
}
