// Quiet refreshes. A refresh of the list or sidebar is morphed into the page (idiomorph):
// nodes that did not change stay untouched, so nothing blinks.
import htmx from 'htmx.org';
import { Idiomorph } from 'idiomorph';

/** Take a row out of the list. */
export function leave(el: HTMLElement): void {
  el.remove();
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
      Idiomorph.morph(target, [...(fragment as DocumentFragment).childNodes], {
        morphStyle: 'innerHTML',
      });
      morphed = target;
      return [target];
    },
  });
  document.body.setAttribute('hx-ext', 'morph');
}
