// Overview cards keep the rows after their fold in templates through a morph (`later.ts`).
import { drawLater, laterHooks } from './later';

/** Before a morph of the Overview: the answer's card rows stay in their template where the card on
 * screen has not drawn them yet (both sides then hold a template, which the morph cannot compare);
 * returns a fix-up to run after the morph that gives those templates the answer's rows. */
function laterForMorph(target: Element, fragment: DocumentFragment): () => void {
  if (!target.querySelector('.quad')) { drawLater(target); drawLater(fragment); return () => undefined; }
  const fresh = new Map<string, DocumentFragment>();
  for (const q of fragment.querySelectorAll<HTMLElement>('.quad')) {
    const key = q.dataset.quad ?? '';
    const t = q.querySelector<HTMLTemplateElement>('template[data-later]');
    if (!t) continue;
    const mine = target.querySelector<HTMLElement>(`.quad[data-quad="${CSS.escape(key)}"] template[data-later]`);
    if (mine) fresh.set(key, t.content.cloneNode(true) as DocumentFragment);
    else drawLater(q);
  }
  return () => {
    for (const [key, rows] of fresh) {
      const t = target.querySelector<HTMLTemplateElement>(`.quad[data-quad="${CSS.escape(key)}"] template[data-later]`);
      t?.content.replaceChildren(rows);
    }
  };
}

const cards = (list: HTMLElement): HTMLElement[] => [...list.querySelectorAll<HTMLElement>('.quad')];

/** Overview cards whose first rows leave room (a tall window): their rows are drawn too. */
function drawShortCards(list: HTMLElement): void {
  for (const q of cards(list)) {
    const ul = q.querySelector<HTMLElement>('.quad-list');
    if (ul?.querySelector('template[data-later]') && ul.scrollHeight <= ul.clientHeight + 1) drawLater(ul);
  }
}


/** Keys act on the card with the cursor (a key that moves to another card draws nothing: the
 * next key there draws it), the pointer and wheel on the card under them. */
function act(list: HTMLElement, e: Event): void {
  const at = e.target instanceof Element && e.target !== list && list.contains(e.target) ? e.target.closest<HTMLElement>('.quad') : null;
  const card = e instanceof KeyboardEvent ? list.querySelector<HTMLElement>('.quad.focus') : at;
  if (card) drawLater(card);
}

export function initLaterCards(): void {
  laterHooks.paint = drawShortCards;
  laterHooks.act = act;
  laterHooks.prep = laterForMorph;
}

