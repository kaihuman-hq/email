// Offline page: go back to the app as soon as the network answers (online event, then every 5 s).
// reload, not replace: the same URL with a #hash would only jump inside this page.
const back = () => location.reload();
async function probe() {
  try {
    const r = await fetch('/manifest.webmanifest', { cache: 'no-store' });
    if (r.ok) back();
  } catch { /* still offline */ }
}
addEventListener('online', probe);
setInterval(probe, 5000);
document.getElementById('retry')?.addEventListener('click', (e) => {
  e.currentTarget.disabled = true;
  void probe().finally(() => { e.currentTarget.disabled = false; });
});
