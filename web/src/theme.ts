// Light/dark: follows the OS until the user toggles; the choice is kept per browser.
const KEY = 'theme';
const media = matchMedia('(prefers-color-scheme: dark)');

const stored = (): string | null => {
  try { return localStorage.getItem(KEY); } catch { return null; }
};
const apply = (t: string) => document.documentElement.setAttribute('data-theme', t);

export function toggleTheme(): void {
  const next = document.documentElement.getAttribute('data-theme') === 'dark' ? 'light' : 'dark';
  apply(next);
  try { localStorage.setItem(KEY, next); } catch { /* private mode: session only */ }
}

export function initTheme(): void {
  media.addEventListener('change', () => {
    if (!stored()) apply(media.matches ? 'dark' : 'light');
  });
  document.addEventListener('click', (e) => {
    if ((e.target as Element).closest('[data-theme-toggle]')) toggleTheme();
  });
}

// Navbar menu: close after a choice; focus the first item on open (Esc closes natively).
export function initBarMenu(): void {
  const m = document.getElementById('bar-menu');
  if (!m) return;
  m.addEventListener('click', (e) => { if ((e.target as Element).closest('a, button')) m.hidePopover?.(); });
  m.addEventListener('toggle', (e) => {
    if ((e as ToggleEvent).newState === 'open') m.querySelector<HTMLElement>('a, button')?.focus();
  });
}
