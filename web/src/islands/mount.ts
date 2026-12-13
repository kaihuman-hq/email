import { keys } from './keys';
import { composer } from './composer';
import { undoToast } from './undo-toast';
import { afterFirstList } from '../after-paint';
import '../agenda';

type Mount = (el: HTMLElement) => void;

// fix2: islands not needed for the first rows are chunks (palette, compose parts, send toast;
// app.js 290 -> 243 KB). The composer stays eager: a form never shows without its Send checks and
// keys. Each chunk loads when its element appears (after the first rows), and all load on idle after
// the first paint, so the first `Ctrl K` / reply / send does not wait for the network. A tab open
// across a deploy asks for a chunk that is gone: that island stays inert.
const lazy = <M>(load: () => Promise<M>, pick: (m: M) => Mount): { load: () => Promise<M>; mount: Mount } => ({
  load,
  // After the first rows: the shell's own islands (the palette) must not compete with them.
  mount: (el) => afterFirstList(() => void load().then((m) => pick(m)(el), () => undefined)),
});
const chunks = {
  palette: lazy(() => import('./palette'), (m) => m.palette),
  'compose-extra': lazy(() => import('./compose-extra'), (m) => m.composeExtra),
  reply: lazy(() => import('./reply'), (m) => m.replyView),
  signature: lazy(() => import('./signature'), (m) => m.signature),
  'agent-draft': lazy(() => import('./agent-draft'), (m) => m.agentDraft),
  attachments: lazy(() => import('./attachments'), (m) => m.attachments),
  'project-field': lazy(() => import('./project-field'), (m) => m.projectField),
  // Rules page only (v21 merge); not preloaded.
  'rule-editor': lazy(() => import('./rule-editor'), (m) => m.ruleEditor),
};
const registry: Record<string, Mount> = { keys, composer, 'undo-toast': undoToast, ...Object.fromEntries(Object.entries(chunks).map(([k, c]) => [k, c.mount])) };

/** An `open-palette` before the palette island is mounted is replayed once it is (its listener is
 * registered in the island's `onMount`). */
let paletteReady = false;
const early: unknown[] = [];
let paletteEl: HTMLElement | null = null;
let paletteStarted = false;
/** fix3: the first early `open-palette` mounts the palette at once (the chunk is preloaded by the
 * shell), not after the first rows. */
const hold = (e: Event) => {
  if (paletteReady) return;
  early.push((e as CustomEvent).detail);
  if (paletteEl) startPalette(paletteEl);
};
registry.palette = (el) => { paletteEl = el; afterFirstList(() => startPalette(el)); };
const startPalette = (el: HTMLElement) => {
  if (paletteStarted) return;
  paletteStarted = true;
  void chunks.palette.load().then((m) => mountPalette(m, el), () => { paletteStarted = false; });
};
const mountPalette = (m: { palette: Mount }, el: HTMLElement) => {
  m.palette(el);
  setTimeout(() => {
    paletteReady = true;
    window.removeEventListener('open-palette', hold);
    for (const detail of early.splice(0)) window.dispatchEvent(new CustomEvent('open-palette', { detail }));
  }, 0);
};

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
  window.addEventListener('open-palette', hold);
  scan(document);
  new MutationObserver(() => scan(document)).observe(document.body, { childList: true, subtree: true });
  const idle = (f: () => void) => ('requestIdleCallback' in window ? requestIdleCallback(f, { timeout: 3000 }) : setTimeout(f, 500));
  afterFirstList(() => idle(() => {
    for (const [k, c] of Object.entries(chunks)) if (k !== 'rule-editor') void c.load().catch(() => undefined);
  }));
}
