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
    // List density (brand rows): `pref:density` = compact keeps the 62px two-line rows; default comfortable.
    if (localStorage.getItem('pref:density') === 'compact') document.documentElement.setAttribute('data-density', 'compact');
    var k = localStorage.getItem('pref:keys');
    if (k === 'off') document.documentElement.setAttribute('data-keys', 'off');
    // Agenda rail: collapsed unless `rail-open` is "1" (twin of rail-core.ts::railOpen).
    if (localStorage.getItem('rail-open') === '1') document.documentElement.setAttribute('data-rail', 'open');
  } catch (e) {}
})();
// v21 first load: start the first list and the sidebar now, while app.js still loads; main.ts swaps
// the answers in (`window.__boot`). Twin of `startUrl` in src/boot-core.ts (boot-core.test.ts).
function __bootUrl(hash, ls, ss, width) {
  var named = { overview: '/overview', home: '/home', today: '/today', zen: '/zen', 'needs-you': '/view/needs-action', label: '/view/label', search: '/search',
    spam: '/spam', 'set-aside': '/view/set-aside', snoozed: '/view/snoozed', dev: '/dev', categories: '/categories',
    todos: '/view/todos', proposed: '/view/proposed', calendar: '/calendar', settings: '/settings', projects: '/projects', sweep: '/sweep' };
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
    // `X-Boot`: the service worker answers with the copy on the device when it has one (sw.js
    // `boot`, marked `X-Offline-Copy`); main.ts then asks the network (`boot.copy`).
    var get = function (p, t) {
      return fetch(p, { credentials: 'same-origin', headers: { 'HX-Request': 'true', 'HX-Target': t, 'HX-Current-URL': location.href, 'X-Boot': '1' } });
    };
    // The body is read here too: by the time main.ts runs, the text is usually there (no extra task).
    var text = function (p, k) {
      return p.then(function (r) {
        if (r.headers.get('X-Offline-Copy')) boot.copy[k] = true;
        return r.status === 200 && !r.redirected ? r.text() : null;
      }).catch(function () { return null; });
    };
    // Today / Home need the browser's offset (today.ts adds it to htmx requests the same way).
    var listUrl = /^\/(today|home)(\?|$)/.test(url) ? url + (url.indexOf('?') < 0 ? '?' : '&') + 'tzo=' + new Date().getTimezoneOffset() : url;
    var boot = { url: url, copy: {} };
    boot.list = text(get(listUrl, 'list'), 'list');
    boot.sidebar = text(get('/sidebar', 'sidebar'), 'sidebar');
    window.__boot = boot;
    // Paint the rows as soon as the page is parsed, before app.js has run (it runs after
    // `interactive`); main.ts then swaps the same text in properly (htmx, cursor, times).
    var html = null;
    var fill = function () {
      if (html === null || document.readyState === 'loading' || boot.taken || boot.filled) return;
      var el = document.getElementById('list');
      if (!el || el.firstChild) return;
      el.innerHTML = html;
      boot.filled = true;
    };
    boot.list.then(function (t) { html = t; fill(); });
    document.addEventListener('readystatechange', fill);
  } catch (e) {}
})();
