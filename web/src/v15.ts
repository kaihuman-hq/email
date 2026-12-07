// Opt-in v15 theme (design proposal): `?v15=1` turns it on, `?v15=0` off; kept in localStorage `theme-v15`.
// public/theme-init.js applies the attribute before first paint; this handles the URL switch.
const KEY = 'theme-v15';

export function initV15(): void {
  const q = new URLSearchParams(location.search).get('v15');
  try {
    if (q === '1') localStorage.setItem(KEY, '1');
    else if (q === '0') localStorage.removeItem(KEY);
  } catch { /* private mode: URL only */ }
  let on = q === '1';
  try { on = on || (q !== '0' && localStorage.getItem(KEY) === '1'); } catch { /* ignore */ }
  document.documentElement.toggleAttribute('data-theme-v15', on);
}
