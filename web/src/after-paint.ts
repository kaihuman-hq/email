// v21: requests that do not change the first screen (`/prefs.json`, `/notify/settings`) wait until the
// first list rows are on screen (or 3 s), so they do not compete with the list and sidebar requests.
let state: 'idle' | 'waiting' | 'done' = 'idle';
const queue: (() => void)[] = [];

function finish(): void {
  if (state === 'done') return;
  state = 'done';
  const q = queue.splice(0);
  // One frame later: the rows are painted, not just in the DOM.
  requestAnimationFrame(() => setTimeout(() => q.forEach((f) => f()), 0));
}

export function afterFirstList(f: () => void): void {
  if (state === 'done') { f(); return; }
  queue.push(f);
  if (state === 'waiting') return;
  state = 'waiting';
  const list = document.getElementById('list');
  if (!list || list.firstElementChild) { setTimeout(finish, 0); return; }
  const mo = new MutationObserver(() => { if (list.firstElementChild) { mo.disconnect(); finish(); } });
  mo.observe(list, { childList: true });
  setTimeout(() => { mo.disconnect(); finish(); }, 3000);
}
