// Quiet refreshes and small motion. A refresh of the list or sidebar is morphed into the page
// (idiomorph): nodes that did not change stay untouched, so nothing blinks. Rows that go
// collapse and fade; rows that arrive grow in. All motion is off under prefers-reduced-motion.
import { keepLazy } from './morph-core';
import { laterHooks } from './later';
import htmx from 'htmx.org';
import { Idiomorph } from 'idiomorph';
import { ensureActions } from './row-actions';

const MS = 170;
const EASE = 'cubic-bezier(.3, 0, .2, 1)';
const still = (): boolean => matchMedia('(prefers-reduced-motion: reduce)').matches;
const isRow = (n: Node): n is HTMLElement => n instanceof HTMLLIElement && !!n.closest('#threads, .quad-list');

// A row that moves under a still pointer gets no :hover until the mouse moves, so its hover actions
// would stay hidden. Track the pointer and mark the row under it with `.hover` (same CSS as :hover).
let pointer: { x: number; y: number } | null = null;
let hovered: Element | null = null;
const clearHover = (): void => { hovered?.classList.remove('hover'); hovered = null; };
export function rehover(): void {
  if (!pointer) return;
  const row = document.elementFromPoint(pointer.x, pointer.y)?.closest('.thread-row') ?? null;
  if (row === hovered) return;
  clearHover();
  hovered = row;
  row?.classList.add('hover');
  ensureActions(row);
}
document.addEventListener('pointermove', (e) => {
  if (e.pointerType === 'touch') return;
  pointer = { x: e.clientX, y: e.clientY };
  clearHover();
}, { passive: true });
document.addEventListener('pointerleave', () => { pointer = null; clearHover(); });

// The leaving row ignores the pointer, so for a few frames nothing is under it and the overlay would
// blink off. Hand `.hover` to the row that slides up into the pointer's spot at the start of the leave.
function handOver(el: HTMLElement): void {
  if (!pointer) return;
  const r = el.getBoundingClientRect();
  if (pointer.x < r.left || pointer.x > r.right || pointer.y < r.top || pointer.y > r.bottom) return;
  // The first visible row after the leaving one in document order, across stack and group borders:
  // the leaving row collapses and everything below slides up by its height.
  const row = [...document.querySelectorAll<HTMLElement>('#list .thread-row')].find((r) =>
    !!(el.compareDocumentPosition(r) & Node.DOCUMENT_POSITION_FOLLOWING) && !el.contains(r) && !r.closest('li.leaving') && r.offsetParent);
  if (!row) return;
  clearHover();
  hovered = row;
  row.classList.add('hover');
  ensureActions(row);
}
// While rows leave, follow the pointer every frame: several collapses at once (a stack and its last
// member) can slide a different row under it than the one handed over. Frames with no row keep the hand-over.
let following = false;
function follow(): void {
  if (following) return;
  following = true;
  const tick = (): void => {
    const row = pointer && document.elementFromPoint(pointer.x, pointer.y)?.closest('.thread-row');
    if (row && row !== hovered) { clearHover(); hovered = row; row.classList.add('hover'); ensureActions(row); }
    if (document.querySelector('li.leaving')) requestAnimationFrame(tick);
    else following = false;
  };
  requestAnimationFrame(tick);
}
/** After a morph the server markup may have dropped `.hover`: put it back (or find the row again). */
function restoreHover(): void {
  if (hovered?.isConnected) { hovered.classList.add('hover'); ensureActions(hovered); }
  else rehover();
}

/** Collapse and fade an element, then remove it. A morph that brings the row back cancels the removal. */
export function leave(el: HTMLElement): void {
  if (el.classList.contains('leaving')) return;
  if (still() || !el.offsetParent) { el.remove(); rehover(); return; }
  handOver(el);
  el.classList.add('leaving');
  follow();
  const done = () => { if (el.classList.contains('leaving')) el.remove(); rehover(); };
  el.animate([{ height: `${el.offsetHeight}px`, opacity: 1 }, { height: '0px', opacity: 0 }], { duration: MS, easing: EASE })
    .finished.then(done, done);
}

function enter(el: HTMLElement): void {
  if (still() || !el.offsetParent) return;
  el.classList.add('entering');
  const done = () => el.classList.remove('entering');
  el.animate([{ height: '0px', opacity: 0 }, { height: `${el.offsetHeight}px`, opacity: 1 }], { duration: MS, easing: EASE })
    .finished.then(done, done);
}

/** A morph can reorder a stack that holds a leaving row (the server sorts it elsewhere): the row would
 * reappear at the new spot, so drop leaving rows inside moved nodes. True when any was dropped. */
function dropMovedLeavers(records: MutationRecord[]): boolean {
  const gone = new Set<Node>();
  records.forEach((r) => r.removedNodes.forEach((n) => gone.add(n)));
  let dropped = false;
  for (const r of records) {
    r.addedNodes.forEach((n) => {
      if (!gone.has(n) || !(n instanceof Element) || !n.isConnected) return;
      const hit = n.matches('li.leaving') ? [n] : [...n.querySelectorAll('li.leaving')];
      hit.forEach((l) => { l.remove(); dropped = true; });
    });
  }
  return dropped;
}

/** The view pills under the list title are built in the browser (view-pills.ts), so a list refresh
 * does not carry them: the morph turned them into the filter chips and removed the rest, and they
 * came back only at settle (~20 ms later). For those frames the pill bar was gone and every row
 * jumped up by its height and back: the flicker after a delete (the list refresh 4 s later, live
 * updates). Put a copy into the new markup at the same place, so the morph leaves them alone. */
function keepClientParts(target: Element, fragment: DocumentFragment): void {
  const pills = target.querySelector(':scope > nav.view-pills');
  if (!pills) return;
  const head = [...fragment.childNodes].find((n): n is Element => n instanceof Element && n.matches('header.list-head'));
  head?.after(pills.cloneNode(true));
}

let morphed: Element | null = null;
/** True (once) when the last swap into `target` was a morph: a refresh, not a new view. */
export const wasMorph = (target: Element | undefined): boolean => {
  const yes = !!target && morphed === target;
  morphed = null;
  return yes;
};

/** Re-fetch a fragment and morph it into `selector`. */
// htmx.ajax rejects on a network error (the error events already ran): no unhandled rejection.
export const refresh = (url: string, selector: string): void => void htmx.ajax('get', url, { target: selector, swap: 'morph' }).catch(() => undefined);

/** Morph a fresh copy of a lazy part into itself (a failed request swaps nothing). */
const refreshEl = (el: Element): void => void htmx.ajax('get', el.getAttribute('hx-get')!, { target: el, swap: 'morph' } as never).catch(() => undefined);

export function initMotion(): void {
  htmx.defineExtension('morph', {
    isInlineSwap: () => false,
    handleSwap(style: string, target: Node, fragment: Node): boolean | Node[] {
      if (style !== 'morph' || !(target instanceof Element)) return false;
      const added: HTMLElement[] = [];
      // Lazy parts (`hx-trigger="load"`, e.g. the Projects mail rows) come empty from the server:
      // keep what they show and re-fetch them after the morph, so a failed re-fetch (502 while the
      // backend restarts) leaves the rows in place instead of an emptied part.
      const lazy: Element[] = [];
      // Records of nodes the morph moved (removed and added again), read synchronously below.
      const watch = new MutationObserver(() => {});
      watch.observe(target, { childList: true, subtree: true });
      // A refresh compares every row: rows still waiting to be drawn (`later.ts`) take part.
      const later = laterHooks.prep(target, fragment as DocumentFragment);
      keepClientParts(target, fragment as DocumentFragment);
      Idiomorph.morph(target, [...(fragment as DocumentFragment).childNodes], {
        morphStyle: 'innerHTML',
        callbacks: {
          beforeNodeMorphed: (old: Node, neu: Node) => !keepLazy(old as Element, neu as Element) || (lazy.push(old as Element), false),
          afterNodeAdded: (n: Node) => { if (isRow(n)) added.push(n); },
          // A row the server no longer lists leaves with the same motion as a local removal.
          beforeNodeRemoved: (n: Node) => {
            // The facts row of an empty state is filled on demand: keep it until it is re-fetched.
            if (n.parentElement?.classList.contains('empty-facts')) return false;
            if (!isRow(n)) return true;
            leave(n);
            return !n.isConnected;
          },
        },
      });
      later();
      const purged = dropMovedLeavers(watch.takeRecords());
      watch.disconnect();
      if (purged) { clearHover(); rehover(); } else restoreHover();
      // A parent that arrived brings its children: animate only the outermost new rows.
      added.filter((n) => !added.some((p) => p !== n && p.contains(n))).forEach(enter);
      target.querySelectorAll('.empty-facts').forEach((f) => htmx.trigger(f, 'refresh'));
      lazy.forEach((el) => { if (el.isConnected) refreshEl(el); });
      morphed = target;
      return [target];
    },
  });
  document.body.setAttribute('hx-ext', 'morph');
}
