// Quiet refreshes and small motion. A refresh of the list or sidebar is morphed into the page
// (idiomorph): nodes that did not change stay untouched, so nothing blinks. Rows that go
// collapse and fade; rows that arrive grow in. All motion is off under prefers-reduced-motion.
import htmx from 'htmx.org';
import { Idiomorph } from 'idiomorph';

const MS = 170;
const EASE = 'cubic-bezier(.3, 0, .2, 1)';
const still = (): boolean => matchMedia('(prefers-reduced-motion: reduce)').matches;
const isRow = (n: Node): n is HTMLElement => n instanceof HTMLLIElement && !!n.closest('#threads, .quad-list');

/** Collapse and fade an element, then remove it. A morph that brings the row back cancels the removal. */
export function leave(el: HTMLElement): void {
  if (el.classList.contains('leaving')) return;
  if (still() || !el.offsetParent) return el.remove();
  el.classList.add('leaving');
  const done = () => { if (el.classList.contains('leaving')) el.remove(); };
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

let morphed: Element | null = null;
/** True (once) when the last swap into `target` was a morph: a refresh, not a new view. */
export const wasMorph = (target: Element | undefined): boolean => {
  const yes = !!target && morphed === target;
  morphed = null;
  return yes;
};

/** Re-fetch a fragment and morph it into `selector`. */
export const refresh = (url: string, selector: string): void => void htmx.ajax('get', url, { target: selector, swap: 'morph' });

export function initMotion(): void {
  htmx.defineExtension('morph', {
    isInlineSwap: () => false,
    handleSwap(style: string, target: Node, fragment: Node): boolean | Node[] {
      if (style !== 'morph' || !(target instanceof Element)) return false;
      const added: HTMLElement[] = [];
      Idiomorph.morph(target, [...(fragment as DocumentFragment).childNodes], {
        morphStyle: 'innerHTML',
        callbacks: {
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
      // A parent that arrived brings its children: animate only the outermost new rows.
      added.filter((n) => !added.some((p) => p !== n && p.contains(n))).forEach(enter);
      target.querySelectorAll('.empty-facts').forEach((f) => htmx.trigger(f, 'refresh'));
      morphed = target;
      return [target];
    },
  });
  document.body.setAttribute('hx-ext', 'morph');
}
