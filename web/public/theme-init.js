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
// v21 first load: start the first list and the sidebar now, while app.js still loads; main.ts swaps
// the answers in (`window.__boot`). Twin of `startUrl` in src/boot-core.ts (boot-core.test.ts).
function __bootUrl(hash, ls, ss, width) {
  var named = { overview: '/overview', zen: '/zen', 'needs-you': '/view/needs-action', label: '/view/label', search: '/search',
    spam: '/spam', 'set-aside': '/view/set-aside', snoozed: '/view/snoozed', dev: '/dev', categories: '/categories',
    todos: '/view/todos', proposed: '/view/proposed', calendar: '/calendar', settings: '/settings' };
  var h = hash, url = null;
  if (!h) {
    var s = ls.getItem('pref:start');
    if (s && s !== 'needs-answer') h = '#' + s;
  }
  if (h) {
    if (h.indexOf('#zen-') === 0) h = '#' + h.slice(5);
    var m = /^#([a-z-]+)(\?.*)?$/.exec(h);
    if (!m) return null;
    var q = m[2] || '';
    var p = Object.prototype.hasOwnProperty.call(named, m[1]) ? named[m[1]]
      : (/^(screener|needs-answer|waiting|feed|paper-trail|done)$/.test(m[1]) ? '/containers/' + m[1] : null);
    if (!p || (p === '/view/label' && q.indexOf('label=') < 0)) return null;
    url = p + q;
  } else url = ls.getItem('overview-first') === '1' && width >= 1600 ? '/overview' : '/containers/needs-answer';
  var u = new URL(url, 'http://x');
  if (u.pathname === '/search' || u.searchParams.has('f')) return url;
  var mem = {};
  try { mem = JSON.parse(ss.getItem('list-filters') || '{}'); } catch (e) {}
  var key = u.pathname === '/view/label' ? '/view/label?label=' + (u.searchParams.get('label') || '') : u.pathname;
  var f = mem && mem[key];
  if (!f) return url;
  return url + (u.search ? '&' : '?') + 'f=' + encodeURIComponent(f);
}
(function () {
  try {
    if (location.pathname !== '/' || !window.fetch) return;
    var url = __bootUrl(location.hash, localStorage, sessionStorage, innerWidth);
    if (!url) return;
    var get = function (p, t) {
      return fetch(p, { credentials: 'same-origin', headers: { 'HX-Request': 'true', 'HX-Target': t, 'HX-Current-URL': location.href } });
    };
    var list = get(url, 'list'), side = get('/sidebar', 'sidebar');
    list.catch(function () {}); side.catch(function () {});
    window.__boot = { url: url, list: list, sidebar: side };
  } catch (e) {}
})();
