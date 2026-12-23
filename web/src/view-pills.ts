// View pills under the list title (brand desktop chrome): clones of the sidebar container links.
// A click runs the sidebar link itself (htmx is wired there), so keys, hash and aria-current stay one path.
import { pills, pillsKey, type Pill, type PillLink } from './view-pills-core';

const LINKS = '#sidebar nav.containers a.container-link';

function read(): { links: PillLink[]; icons: Map<string, Element | null> } {
  const icons = new Map<string, Element | null>();
  const links = [...document.querySelectorAll<HTMLAnchorElement>(LINKS)].map((a) => {
    const url = a.getAttribute('hx-get') ?? '';
    icons.set(url, a.querySelector('svg'));
    const c = a.querySelector('.count');
    return {
      url,
      label: a.querySelector('.label')?.textContent ?? '',
      n: c?.textContent ?? '',
      unread: !!c?.classList.contains('count-unread'),
      current: a.getAttribute('aria-current') === 'true',
    };
  });
  return { links, icons };
}

function pill(p: Pill, icon: Element | null): HTMLButtonElement {
  const b = document.createElement('button');
  b.type = 'button';
  b.className = p.current ? 'vp on' : 'vp';
  b.dataset.vp = p.url;
  b.title = p.label;
  if (p.current) b.setAttribute('aria-current', 'true');
  b.setAttribute('aria-label', p.n ? `${p.label}, ${p.n}${p.unread ? ' unread' : ''}` : p.label);
  if (icon) b.append(icon.cloneNode(true));
  const l = document.createElement('span');
  l.className = 'vp-label';
  l.textContent = p.label;
  b.append(l);
  if (p.n) {
    const n = document.createElement('span');
    n.className = 'vp-n';
    n.textContent = p.n;
    b.append(n);
  }
  if (p.dot) {
    const d = document.createElement('span');
    d.className = 'vp-dot';
    d.setAttribute('aria-hidden', 'true');
    b.append(d);
  }
  return b;
}

export function syncPills(): void {
  const head = document.querySelector('#list > header.list-head');
  const old = document.querySelector('#list > nav.view-pills');
  const { links, icons } = read();
  const ps = head ? pills(links) : null;
  if (!ps) { old?.remove(); return; }
  const key = pillsKey(ps);
  if (old instanceof HTMLElement && old.dataset.key === key && old.previousElementSibling === head) return;
  const nav = document.createElement('nav');
  nav.className = 'view-pills';
  nav.setAttribute('aria-label', 'Mail lists');
  nav.dataset.key = key;
  nav.append(...ps.map((p) => pill(p, icons.get(p.url) ?? null)));
  old?.remove();
  head!.after(nav);
}

export function initViewPills(): void {
  document.body.addEventListener('click', (e) => {
    const b = (e.target as Element | null)?.closest?.<HTMLElement>('#list .vp[data-vp]');
    if (!b) return;
    const a = [...document.querySelectorAll<HTMLElement>(LINKS)].find((x) => x.getAttribute('hx-get') === b.dataset.vp);
    a?.click();
  });
  document.body.addEventListener('htmx:afterSettle', syncPills);
  syncPills();
}
