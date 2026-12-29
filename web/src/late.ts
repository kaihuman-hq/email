// One chunk for the modules started after the first rows (keeps app.js under its budget).
import { initNotify } from './notify';
import { initZero } from './zero';
import { initBuildCheck } from './build-check';
import { initHome } from './home';
import { initViewPills } from './view-pills';
// Delete proposals (Keep buttons, `Shift D`); `keys.ts` imports it on demand (app.js budget).
import { initProposals } from './proposals';
// Agenda rail toggle (CSS state is set before paint by theme-init.js); starts itself on import.
import './rail';
// Sweep view (zero plan F1) and rule suggestion lines (F2).
import { initSweep } from './sweep';
import { initSuggest } from './suggest-toast';
// Quick tooltips with keys for the app's controls (native-feel P1).
import { initTooltips } from './tooltip';
// Offline queue: actions and mail written without a connection, sent once it is back.
import { initOffline } from './offline-queue';
// Kept views: going back to a list view shows its element again (`view-park.ts`).
import { initViewPark } from './view-park';
import { initLaterCards } from './later-cards';
// Views fetched ahead when idle (and built into kept views): starts after the first rows anyway.
import { initViewPrefetch } from './view-prefetch';

export function initLate(): void {
  for (const f of [initNotify, initZero, initBuildCheck, initHome, initViewPills, initProposals, initSweep, initSuggest, initTooltips, initOffline, initViewPark, initLaterCards, initViewPrefetch]) {
    try { f(); } catch { /* one failing module must not stop the others */ }
  }
}
