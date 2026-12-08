// Sets data-theme before first paint (a file, not inline, so the CSP can say script-src 'self').
(function () {
  var t = null;
  try { t = localStorage.getItem('theme'); } catch (e) {}
  if (t !== 'light' && t !== 'dark') t = matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
  document.documentElement.setAttribute('data-theme', t);
})();
// Interface size (Settings, v20): `pref:zoom` is mirrored from the server by settings.ts.
(function () {
  try {
    var z = localStorage.getItem('pref:zoom');
    if (z && z !== 'auto') document.documentElement.setAttribute('data-zoom', z);
    var k = localStorage.getItem('pref:keys');
    if (k === 'off') document.documentElement.setAttribute('data-keys', 'off');
  } catch (e) {}
})();
