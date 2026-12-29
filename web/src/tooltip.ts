// native-feel P1: quick tooltips for the app's own controls instead of the browser's slow `title`
// box. On the first hover a `title` moves to `data-tip` (so the browser box never shows); the tip
// shows after 450 ms, at once while the pointer moves along a bar, with the key from the title.
// Mouse only; touch and keyboard keep what they had. Loaded with the late chunk (late.ts).
import { parseTip, place, tipDelay } from './tooltip-core';

const SKIP = 'input, textarea, select, iframe, [contenteditable]';
let tip: HTMLElement | null = null;
let owner: HTMLElement | null = null;
let timer: ReturnType<typeof setTimeout> | undefined;
let warmUntil = 0;

function box(): HTMLElement {
  if (tip) return tip;
  tip = document.createElement('div');
  tip.className = 'tip';
  tip.setAttribute('role', 'tooltip');
  tip.setAttribute('popover', 'manual');
  document.body.append(tip);
  return tip;
}

/** Move a fresh `title` (morphs and code put it back) to `data-tip`, keeping the accessible text. */
function adopt(t: HTMLElement): string {
  const title = t.getAttribute('title');
  if (title) {
    t.dataset.tip = title;
    t.removeAttribute('title');
    if (!t.hasAttribute('aria-label') && !t.textContent?.trim()) t.setAttribute('aria-label', title);
    else if (!t.hasAttribute('aria-description')) t.setAttribute('aria-description', title);
  }
  return t.dataset.tip ?? '';
}

function show(t: HTMLElement): void {
  if (!t.isConnected || owner !== t) return;
  const { text, key } = parseTip(t.dataset.tip ?? '');
  if (!text) return;
  const d = box();
  d.replaceChildren(text);
  if (key) d.append(Object.assign(document.createElement('kbd'), { textContent: key }));
  d.showPopover();
  const at = place(t.getBoundingClientRect(), d.offsetWidth, d.offsetHeight, innerWidth, innerHeight);
  d.style.translate = `${at.x}px ${at.y}px`;
}

function hide(): void {
  clearTimeout(timer);
  owner = null;
  if (tip?.matches(':popover-open')) {
    tip.hidePopover();
    warmUntil = performance.now() + 600;
  }
}

export function initTooltips(): void {
  document.addEventListener('pointerover', (e) => {
    if (e.pointerType !== 'mouse') return;
    const t = (e.target as Element).closest?.<HTMLElement>('[title], [data-tip]') ?? null;
    if (t === owner) return;
    const wasOpen = !!tip?.matches(':popover-open');
    hide();
    if (wasOpen) warmUntil = performance.now() + 600;
    if (!t || t.closest(SKIP) || !adopt(t)) return;
    owner = t;
    timer = setTimeout(() => show(t), tipDelay(performance.now(), warmUntil));
  }, { passive: true });
  for (const ev of ['pointerdown', 'keydown', 'wheel', 'blur']) addEventListener(ev, hide, { capture: true, passive: true });
  document.addEventListener('htmx:beforeSwap', hide);
}
