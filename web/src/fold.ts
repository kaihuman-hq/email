// Message fold in the reader (v20 D4). The server renders `li.message.folded` (header line + one
// line of text, the frame document waiting in `data-srcdoc`); this opens them and walks the
// messages: `J` / `K` move the cursor, `o` / Enter open the folded one, `Shift E` opens all.
import { sizeFrames } from './images';
import { stepCursor } from './fold-core';
import { KEYMAP, remap } from './keymap';
import { chordTracker, translateKey } from './keymap-core';

const messages = (): HTMLElement[] => [...document.querySelectorAll<HTMLElement>('#pane article.thread li.message')];
const reading = (): boolean => !!document.getElementById('app')?.classList.contains('has-pane');
const typing = (t: EventTarget | null): boolean => t instanceof HTMLElement && (t.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName));

/** Open a folded message: the frame gets its document, sized like any other. */
export function openFolded(li: HTMLElement): void {
  if (!li.classList.contains('folded')) return;
  li.classList.remove('folded');
  li.removeAttribute('tabindex');
  // The frame waits in an inert <template>: put it in the page, then give it its document.
  const t = li.querySelector<HTMLTemplateElement>('template.fold-tpl');
  if (t) t.replaceWith(t.content);
  const f = li.querySelector<HTMLIFrameElement>('iframe[data-srcdoc]');
  if (f) {
    f.srcdoc = f.dataset.srcdoc ?? '';
    f.removeAttribute('data-srcdoc');
  }
  sizeFrames(li);
}

function setCur(li: HTMLElement | undefined): void {
  if (!li) return;
  messages().forEach((m) => m.classList.toggle('msg-cur', m === li));
  li.scrollIntoView({ block: 'nearest' });
}

const curIndex = (): number => messages().findIndex((m) => m.classList.contains('msg-cur'));

export function initFold(): void {
  // A click on the header line or the one-line text opens it.
  document.addEventListener('click', (e) => {
    const li = (e.target as HTMLElement | null)?.closest<HTMLElement>('#pane li.message.folded');
    if (!li || (e.target as HTMLElement).closest('a, [data-from-sender]')) return;
    openFolded(li);
    setCur(li);
  });
  const chord = chordTracker();
  document.addEventListener('keydown', (e) => {
    if (!reading() || typing(e.target) || e.ctrlKey || e.metaKey || e.altKey) return;
    if (chord.step(e.key, Date.now())) return; // second key of `g x` / `* x` is not ours
    if (document.querySelector('dialog[open], .palette-backdrop:not([hidden])')) return;
    const all = messages();
    if (!all.length) return;
    // Key remap (namespace `reader`, rows fold-*): a target acts as the original key, a freed original is dead.
    const key = e.key.length === 1 ? translateKey(e.key, remap(), KEYMAP, 'reader') : e.key;
    if (key === 'dead') return;
    if (key === 'J' || key === 'K') {
      e.preventDefault();
      setCur(all[stepCursor(curIndex(), all.length, key === 'J' ? 1 : -1)]);
    } else if (key === 'E') {
      e.preventDefault();
      all.forEach(openFolded);
    } else if (key === 'o' || (key === 'Enter' && !(e.target as HTMLElement | null)?.closest('button, a, input, select, textarea'))) {
      const cur = all[curIndex()];
      if (cur?.classList.contains('folded')) {
        e.preventDefault();
        openFolded(cur);
      }
    }
  });
}
