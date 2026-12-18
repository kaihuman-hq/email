// Recipient autocomplete for To/Cc/Bcc: comma-separated, fed by GET /contacts/suggest (local cache).
// Compose redesign WP-1: chip skin + head toggles live in the `compose-head.ts` chunk.
interface Contact { name: string; email: string }

const fmt = (c: Contact) => (c.name ? `${c.name.replace(/[<>",;\u0000-\u001f\u007f]/g, '')} <${c.email}>` : c.email);

function attach(input: HTMLInputElement): void {
  if (input.dataset.suggest) return;
  input.dataset.suggest = '1';
  input.setAttribute('role', 'combobox');
  input.setAttribute('aria-autocomplete', 'list');
  input.setAttribute('aria-expanded', 'false');
  const row = input.closest('.row') as HTMLElement | null;
  const box = document.createElement('ul');
  box.className = 'suggest';
  box.id = `suggest-${Math.random().toString(36).slice(2, 8)}`;
  box.setAttribute('role', 'listbox');
  box.hidden = true;
  input.setAttribute('aria-controls', box.id);
  (row ?? input.parentElement)?.append(box);

  let items: Contact[] = [];
  let active = -1;
  let seq = 0;
  let timer = 0;

  // The fragment being typed: text after the last comma/semicolon.
  const split = () => {
    const v = input.value;
    const i = Math.max(v.lastIndexOf(','), v.lastIndexOf(';'));
    return { head: v.slice(0, i + 1), term: v.slice(i + 1).trim() };
  };
  const close = () => {
    box.hidden = true;
    items = [];
    active = -1;
    input.setAttribute('aria-expanded', 'false');
    input.removeAttribute('aria-activedescendant');
  };
  const mark = () => {
    box.querySelectorAll('li').forEach((li, i) => {
      li.classList.toggle('active', i === active);
      li.setAttribute('aria-selected', String(i === active));
      if (i === active) input.setAttribute('aria-activedescendant', li.id);
    });
  };
  const pick = (i: number) => {
    const c = items[i];
    if (!c) return;
    const { head } = split();
    input.value = `${head}${head ? ' ' : ''}${fmt(c)}, `;
    close();
    input.dispatchEvent(new Event('input', { bubbles: true }));
    input.focus();
  };
  const render = () => {
    box.replaceChildren(
      ...items.map((c, i) => {
        const li = document.createElement('li');
        li.id = `${box.id}-${i}`;
        li.setAttribute('role', 'option');
        const n = document.createElement('strong');
        n.textContent = c.name || c.email;
        li.append(n);
        if (c.name) {
          const a = document.createElement('span');
          a.textContent = c.email;
          li.append(a);
        }
        li.addEventListener('mousedown', (e) => { e.preventDefault(); pick(i); });
        return li;
      }),
    );
    box.hidden = !items.length;
    input.setAttribute('aria-expanded', String(items.length > 0));
    active = items.length ? 0 : -1;
    mark();
  };
  const fetchSuggestions = async () => {
    const { term } = split();
    if (!term) return close();
    const me = ++seq;
    try {
      const r = await fetch(`/contacts/suggest?q=${encodeURIComponent(term.replace(/^.*</, ''))}`, { headers: { accept: 'application/json' } });
      if (!r.ok || me !== seq) return;
      items = (await r.json()) as Contact[];
      render();
    } catch { close(); }
  };

  input.addEventListener('input', () => {
    clearTimeout(timer);
    if (!split().term) { seq++; close(); return; }
    timer = window.setTimeout(() => void fetchSuggestions(), 120);
  });
  input.addEventListener('keydown', (e) => {
    if (box.hidden) return;
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      active = (active + (e.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length;
      mark();
    } else if (e.key === 'Enter' || e.key === 'Tab') {
      if (active >= 0) { e.preventDefault(); e.stopPropagation(); pick(active); }
    } else if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation(); // close the list, not the composer
      close();
    }
  });
  input.addEventListener('blur', () => setTimeout(close, 100));
}

export function enhanceRecipients(form: HTMLFormElement): void {
  form.querySelectorAll<HTMLInputElement>('input[data-recipients]').forEach(attach);
  // Chip skin, Cc / Bcc / Details toggles, From "via": a chunk (keeps app.js in budget).
  if (form.classList.contains('cx')) void import('./compose-head').then((m) => m.composeHead(form));
}
