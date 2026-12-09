import { keys } from './keys';
import { palette } from './palette';
import { composer } from './composer';
import { undoToast } from './undo-toast';
import { composeExtra } from './compose-extra';
import { replyView } from './reply';
import { signature } from './signature';
import { attachments } from './attachments';
import '../agenda';

type Mount = (el: HTMLElement) => void;
const registry: Record<string, Mount> = { keys, palette, composer, 'undo-toast': undoToast, // Rules page only: its own chunk (v21 merge).
  'rule-editor': (el) => void import('./rule-editor').then((m) => m.ruleEditor(el), () => undefined), 'compose-extra': composeExtra, reply: replyView, signature, attachments };

function scan(root: ParentNode): void {
  root.querySelectorAll<HTMLElement>('[data-island]').forEach((el) => {
    if (el.dataset.mounted) return;
    const m = registry[el.dataset.island ?? ''];
    if (!m) return;
    el.dataset.mounted = '1';
    m(el);
  });
}

export function mountIslands(): void {
  scan(document);
  new MutationObserver(() => scan(document)).observe(document.body, { childList: true, subtree: true });
}
