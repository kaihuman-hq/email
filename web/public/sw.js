// Service worker: Web Push for new mail while no tab is open (UX v11-c).
// Pushes carry no payload; the worker asks the server what to show (`GET /notify/pending`).
self.addEventListener('install', () => self.skipWaiting());
self.addEventListener('activate', (e) => e.waitUntil(self.clients.claim()));

const focusedClient = async () => {
  const list = await self.clients.matchAll({ type: 'window', includeUncontrolled: true });
  return list.find((c) => c.visibilityState === 'visible' && c.focused);
};

self.addEventListener('push', (e) => {
  e.waitUntil((async () => {
    if (await focusedClient()) return; // the user is looking at the app
    let notes = [];
    try {
      const since = Math.floor(Date.now() / 1000) - 120;
      const r = await fetch(`/notify/pending?since=${since}`, { credentials: 'same-origin', headers: { accept: 'application/json' } });
      if (r.ok) notes = await r.json();
    } catch { /* offline: generic note below */ }
    if (!Array.isArray(notes) || notes.length === 0) {
      return self.registration.showNotification('New mail', { tag: 'push', icon: '/apple-touch-icon.png' });
    }
    await Promise.all(notes.slice(0, 3).map((n) => self.registration.showNotification(n.title, {
      body: n.body,
      tag: n.thrid ? `thr-${n.thrid}` : `note-${n.id}`,
      renotify: true,
      icon: '/apple-touch-icon.png',
      data: { thrid: n.thrid ? String(n.thrid) : null, ...(n.url ? { url: n.url } : {}) },
    })));
  })());
});

self.addEventListener('notificationclick', (e) => {
  e.notification.close();
  const thrid = e.notification.data?.thrid;
  const url = e.notification.data?.url;
  e.waitUntil((async () => {
    const list = await self.clients.matchAll({ type: 'window', includeUncontrolled: true });
    const c = list[0];
    if (c) {
      await c.focus();
      if (url && !thrid) { try { await c.navigate(new URL(url, c.url).href); } catch { /* keep the window */ } return; }
      if (thrid) c.postMessage({ type: 'open-thread', thrid });
      return;
    }
    await self.clients.openWindow(thrid ? `/?open=${encodeURIComponent(thrid)}` : `/${url || ''}`);
  })());
});
