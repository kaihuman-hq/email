import htmx from 'htmx.org';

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
  const act = (a: string) => document.querySelector<HTMLElement>(`#pane [data-action=${a}]`)?.click();

  document.addEventListener('keydown', (e) => {
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
      e.preventDefault();
      window.dispatchEvent(new CustomEvent('open-palette'));
      return;
    }
    if (e.key === 'Escape') {
      if (typing(e.target)) (e.target as HTMLElement).blur();
      return;
    }
    if (typing(e.target) || e.metaKey || e.ctrlKey || e.altKey) return;
    switch (e.key) {
      case 'j': move(1); break;
      case 'k': move(-1); break;
      case 'o':
      case 'Enter': {
        const s = document.querySelector<HTMLElement>('#list .thread-row.selected');
        if (s) { e.preventDefault(); s.click(); }
        break;
      }
      case 'e': act('archive'); break;
      case 'r': act('reply'); break;
      case 'w': act('waiting'); break;
      case 'p': act('promote'); break;
      case '/': e.preventDefault(); document.getElementById('q')?.focus(); break;
      default: return;
    }
  });
  // Keep selection fresh after list swaps.
  void htmx;
}
