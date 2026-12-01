import htmx from 'htmx.org';
import { archive, kaihuman, reply, waiting } from './actions';

const typing = (t: EventTarget | null): boolean => {
  const el = t as HTMLElement | null;
  return !!el && (/^(INPUT|TEXTAREA|SELECT)$/.test(el.tagName) || el.isContentEditable);
};

export function keys(): void {
  const rows = () => [...document.querySelectorAll<HTMLElement>('#list .thread-row')];
  const move = (d: number) => {
    const r = rows();
    if (!r.length) return;
    const i = r.findIndex((x) => x.classList.contains('selected'));
    const n = r[Math.min(r.length - 1, Math.max(0, i < 0 ? (d > 0 ? 0 : r.length - 1) : i + d))]!;
    r.forEach((x) => x.classList.remove('selected'));
    n.classList.add('selected');
    n.scrollIntoView({ block: 'nearest' });
  };
  const pick = () =>
    document.querySelector<HTMLInputElement>('#list .thread-row.selected')?.closest('li')?.querySelector<HTMLInputElement>('input.pick')?.click();

  document.addEventListener('keydown', (e) => {
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
      e.preventDefault();
      window.dispatchEvent(new CustomEvent('open-palette'));
      return;
    }
    if (e.key === 'Escape') {
      if (typing(e.target)) (e.target as HTMLElement).blur();
      else document.querySelector<HTMLElement>('#pane [data-back]')?.click();
      return;
    }
    if (typing(e.target) || e.metaKey || e.ctrlKey || e.altKey) return;
    switch (e.key) {
      case 'j': move(1); break;
      case 'k': move(-1); break;
      case 'o':
      case 'Enter': {
        const s = document.querySelector<HTMLElement>('#list .thread-row.selected');
        // Enter on a focused control (row, button) keeps its native action.
        const free = e.target === document.body || e.target === s;
        if (s && (e.key === 'o' || free)) { e.preventDefault(); s.click(); }
        break;
      }
      case 'e': archive(); break;
      case 'r': reply(); break;
      case 'w': waiting(); break;
      case 'p': kaihuman(); break;
      case 'x': pick(); break;
      case 'c': void htmx.ajax('get', '/compose', '#pane'); break;
      case '/': e.preventDefault(); document.getElementById('q')?.focus(); break;
      default: return;
    }
  });
}
