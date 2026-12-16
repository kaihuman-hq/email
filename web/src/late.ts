// One chunk for the modules started after the first rows (keeps app.js under its budget).
import { initNotify } from './notify';
import { initZero } from './zero';
import { initBuildCheck } from './build-check';
import { initHome } from './home';
import { initViewPills } from './view-pills';
// Agenda rail toggle (CSS state is set before paint by theme-init.js); starts itself on import.
import './rail';

export function initLate(): void {
  for (const f of [initNotify, initZero, initBuildCheck, initHome, initViewPills]) {
    try { f(); } catch { /* one failing module must not stop the others */ }
  }
}
