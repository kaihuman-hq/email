// Sets data-theme before first paint (a file, not inline, so the CSP can say script-src 'self').
(function () {
  var t = null;
  try { t = localStorage.getItem('theme'); } catch (e) {}
  if (t !== 'light' && t !== 'dark') t = matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
  document.documentElement.setAttribute('data-theme', t);
  // Opt-in v15 design proposal (src/v15.ts handles ?v15=1 / ?v15=0).
  try { if (localStorage.getItem('theme-v15') === '1') document.documentElement.setAttribute('data-theme-v15', ''); } catch (e) {}
})();
