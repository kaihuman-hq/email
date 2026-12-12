// Home view chunk (loaded by late.ts): hover / focus tooltips for `[data-tip]` marks and the
// remembered range of the segmented controls (localStorage `home:<name>`). Charts work without it.
import { CHOICES, storedChoice, tipPos } from './home-core';

let tip: HTMLDivElement | null = null;
let on: Element | null = null;

function hide(): void {
  on?.classList.remove('tip-on');
  on = null;
  tip?.remove();
  tip = null;
}

function show(el: Element): void {
  if (el === on) return;
  hide();
  const text = el.getAttribute('data-tip');
  if (!text) return;
  on = el;
  el.classList.add('tip-on');
  tip = document.createElement('div');
  tip.className = 'home-tip';
  tip.setAttribute('role', 'tooltip');
  tip.textContent = text;
  document.body.append(tip);
  const p = tipPos(el.getBoundingClientRect(), tip.offsetWidth, window.innerWidth);
  tip.style.left = `${p.x}px`;
  tip.style.top = `${p.y}px`;
}

function restore(root: ParentNode): void {
  for (const name of Object.keys(CHOICES)) {
    let raw: string | null = null;
    try { raw = localStorage.getItem(`home:${name}`); } catch { /* storage off */ }
    const v = storedChoice(name, raw);
    const input = v && root.querySelector<HTMLInputElement>(`input[name="${name}"][value="${v}"]`);
    if (input) input.checked = true;
  }
  // Narrow screens scroll the heat map: show the newest weeks first.
  for (const s of root.querySelectorAll<HTMLElement>('.hm-scroll')) s.scrollLeft = s.scrollWidth;
}

export function initHome(): void {
  document.addEventListener('pointerover', (e) => {
    const el = (e.target as Element).closest?.('.home [data-tip]');
    if (el) show(el); else if (on) hide();
  });
  document.addEventListener('scroll', hide, true);
  document.addEventListener('change', (e) => {
    const t = e.target as HTMLInputElement;
    if (t.type === 'radio' && t.name in CHOICES && t.closest('.home')) {
      try { localStorage.setItem(`home:${t.name}`, t.value); } catch { /* storage off */ }
    }
  });
  document.addEventListener('htmx:afterSettle', () => {
    hide();
    const h = document.querySelector('#list .home');
    if (h) restore(h);
  });
  const h = document.querySelector('#list .home');
  if (h) restore(h);
}
